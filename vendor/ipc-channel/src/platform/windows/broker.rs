//! Cambio local de Oxido: el navegador guarda y reparte los accesos que viajan entre procesos.
//!
//! Para mandar un canal o memoria compartida hay que copiar un identificador («handle») de un proceso
//! a otro. La librería original lo hace abriendo el proceso que creó el canal con permiso para copiar
//! los suyos (`PROCESS_DUP_HANDLE`), y con ese permiso una página manipulada podría hacerse con todo el
//! navegador: ningún aislamiento serviría de nada.
//!
//! Aquí lo que viaja en el mensaje es un resguardo de 122 bits al azar. El identificador se queda en
//! el navegador hasta que quien lee el mensaje entrega el resguardo:
//!
//! - El navegador guarda y recoge directamente en su lista ([`Escrow`]).
//! - Una página lo pide por su enlace, una tubería sin nombre que recibe al nacer como entrada
//!   estándar. El navegador, que la creó y sí puede abrirla, trae o lleva el identificador.
//! - Al nacer, una página no hereda nada más (ver [`create`]).
//! - Si se pide, nace dentro de un contenedor de aplicación propio (ver [`app_container`]).
//!
//! Una página no abre nunca otro proceso, y solo puede recoger lo que alguien le haya mandado. Lo que
//! se envía de una página a otra también pasa por el navegador.
//!
//! Lo que se guarda y nadie recoge, porque el canal se cerró sin leer el mensaje, se queda en la lista
//! hasta que el navegador se cierra. En la librería original pasa lo mismo en el proceso de destino.

use std::collections::HashMap;
use std::ffi::{c_void, OsStr};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::os::windows::process::ExitStatusExt;
use std::process::{Command, ExitStatus};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use std::{env, iter, mem, thread};

use uuid::Uuid;
use windows::core::{BOOL, Error as WinError, PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    DuplicateHandle, SetHandleInformation, DUPLICATE_CLOSE_SOURCE, DUPLICATE_HANDLE_OPTIONS,
    DUPLICATE_SAME_ACCESS, ERROR_INVALID_HANDLE, ERROR_NOT_FOUND, HANDLE,
    HANDLE_FLAGS, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
};
use windows::Win32::Security::{
    AllocateAndInitializeSid, FreeSid, PSID, SECURITY_CAPABILITIES, SID_IDENTIFIER_AUTHORITY,
    TOKEN_ALL_ACCESS,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileA, GetFileType, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_FIRST_PIPE_INSTANCE,
    FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_MODE, FILE_TYPE_PIPE, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Console::{
    GetStdHandle, SetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
};
use windows::Win32::System::JobObjects::{
    CreateJobObjectW, JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_UILIMIT_DESKTOP,
    JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
};
use windows::Win32::System::Memory::{FILE_MAP_READ, SECTION_QUERY};
use windows::Win32::System::Pipes::{
    CreateNamedPipeA, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
};
use windows::Win32::System::Threading::{
    CreateProcessAsUserW, CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess,
    GetExitCodeProcess, OpenProcessToken,
    InitializeProcThreadAttributeList, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject, CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT, INFINITE,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_DUP_HANDLE, PROCESS_INFORMATION,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
    PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, STARTUPINFOW,
};

use super::{
    make_pipe_id, make_pipe_name, OsIpcReceiver, OsIpcSender, WinHandle, CURRENT_PROCESS_HANDLE,
};

pub(super) type Token = [u8; 16];

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u8)]
pub(super) enum Kind {
    /// Un extremo de un canal.
    Channel = 1,
    /// Memoria compartida. Se entrega sin permiso de escritura: varios procesos leen la misma.
    Memory = 2,
}

impl Kind {
    fn from_byte(byte: u8) -> io::Result<Kind> {
        match byte {
            1 => Ok(Kind::Channel),
            2 => Ok(Kind::Memory),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    /// Permisos con los que se copia, y el indicador que los conserva si no hay que recortarlos.
    fn access(self) -> (u32, DUPLICATE_HANDLE_OPTIONS) {
        match self {
            Kind::Channel => (0, DUPLICATE_SAME_ACCESS),
            Kind::Memory => (FILE_MAP_READ.0 | SECTION_QUERY.0, Default::default()),
        }
    }
}

/// Lo que está de camino, por su resguardo. Solo se usa en el navegador.
type Escrow = HashMap<Token, (Kind, WinHandle)>;

static ESCROW: LazyLock<Mutex<Escrow>> = LazyLock::new(Default::default);

fn escrow() -> MutexGuard<'static, Escrow> {
    ESCROW.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// El enlace con el navegador. Solo lo tiene el proceso de una página.
static LINK: OnceLock<Mutex<File>> = OnceLock::new();

const DEPOSIT: u8 = 1;
const REDEEM: u8 = 2;
/// Más de lo que cabe en un mensaje. Evita que una página pida memoria sin fin.
const MAX_ITEMS: usize = 8192;

/// Pasa un identificador de un proceso a otro y lo cierra en el primero.
fn transfer(
    source: &WinHandle,
    handle: HANDLE,
    target: &WinHandle,
    (access, options): (u32, DUPLICATE_HANDLE_OPTIONS),
) -> Result<HANDLE, WinError> {
    // Los valores negativos no son identificadores: representan al propio proceso o a su hilo.
    if handle.0 as isize <= 0 {
        return Err(ERROR_INVALID_HANDLE.into());
    }
    let mut moved = INVALID_HANDLE_VALUE;
    unsafe {
        DuplicateHandle(
            source.as_raw(),
            handle,
            target.as_raw(),
            &mut moved,
            access,
            false,
            options | DUPLICATE_CLOSE_SOURCE,
        )?;
    }
    Ok(moved)
}

/// Trae al navegador lo que tiene `source`.
fn collect(source: &WinHandle, items: &[(Kind, HANDLE)]) -> Result<Vec<(Kind, WinHandle)>, WinError> {
    // Se traen todos aunque falle uno: el proceso de origen los da por entregados.
    let taken: Vec<_> = items
        .iter()
        .map(|(kind, handle)| {
            let taken = transfer(source, *handle, &CURRENT_PROCESS_HANDLE, kind.access())?;
            Ok((*kind, WinHandle::new(taken)))
        })
        .collect();
    taken.into_iter().collect()
}

/// Guarda cada cosa y devuelve su resguardo.
fn store(items: Vec<(Kind, WinHandle)>) -> Vec<Token> {
    let mut escrow = escrow();
    items
        .into_iter()
        .map(|item| {
            let token = Uuid::new_v4().into_bytes();
            escrow.insert(token, item);
            token
        })
        .collect()
}

/// Saca de la lista lo que corresponde a esos resguardos. Cada uno sirve una vez.
fn withdraw(tokens: &[(Kind, Token)]) -> Result<Vec<WinHandle>, WinError> {
    let mut escrow = escrow();
    let taken: Vec<_> = tokens
        .iter()
        .map(|(kind, token)| escrow.remove(token).filter(|(found, _)| found == kind))
        .collect();
    drop(escrow);
    taken
        .into_iter()
        .map(|item| item.map(|(_, handle)| handle).ok_or_else(|| ERROR_NOT_FOUND.into()))
        .collect()
}

/// Entrega algo para que viaje en un mensaje.
pub(super) fn deposit(mut items: Vec<(Kind, WinHandle)>) -> Result<Vec<Token>, WinError> {
    if items.is_empty() {
        return Ok(vec![]);
    }
    // A partir de aquí los cierra quien se los queda, también si algo falla.
    let raw: Vec<_> = items.iter_mut().map(|(kind, handle)| (*kind, handle.take_raw())).collect();
    let Some(link) = LINK.get() else {
        return collect(&CURRENT_PROCESS_HANDLE, &raw).map(store);
    };
    let mut request = Vec::with_capacity(raw.len() * 9);
    for (kind, handle) in &raw {
        request.push(*kind as u8);
        request.extend_from_slice(&(handle.0 as u64).to_le_bytes());
    }
    let reply = ask(link, DEPOSIT, raw.len(), &request, mem::size_of::<Token>())?;
    Ok(reply.chunks_exact(16).map(|token| token.try_into().unwrap()).collect())
}

/// Recoge lo que venía en un mensaje.
pub(super) fn redeem(tokens: &[(Kind, Token)]) -> Result<Vec<WinHandle>, WinError> {
    if tokens.is_empty() {
        return Ok(vec![]);
    }
    let Some(link) = LINK.get() else {
        return withdraw(tokens);
    };
    let mut request = Vec::with_capacity(tokens.len() * 17);
    for (kind, token) in tokens {
        request.push(*kind as u8);
        request.extend_from_slice(token);
    }
    let reply = ask(link, REDEEM, tokens.len(), &request, mem::size_of::<u64>())?;
    Ok(reply
        .chunks_exact(8)
        .map(|value| WinHandle::new(HANDLE(u64::from_le_bytes(value.try_into().unwrap()) as _)))
        .collect())
}

/// Una pregunta al navegador, desde una página: operación, cuántos y los datos de cada uno. La
/// respuesta empieza por un código de error de Windows, que es 0 si todo ha ido bien.
fn ask(
    link: &Mutex<File>,
    operation: u8,
    count: usize,
    items: &[u8],
    reply_size: usize,
) -> Result<Vec<u8>, WinError> {
    let mut message = Vec::with_capacity(5 + items.len());
    message.push(operation);
    message.extend_from_slice(&(count as u32).to_le_bytes());
    message.extend_from_slice(items);

    let mut link = link.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    link.write_all(&message)?;
    let status = read_u32(&mut link)?;
    if status != 0 {
        return Err(WinError::from_hresult(windows::core::HRESULT(status as i32)));
    }
    let mut reply = vec![0; count * reply_size];
    link.read_exact(&mut reply)?;
    Ok(reply)
}

fn read_u32(link: &mut File) -> io::Result<u32> {
    let mut bytes = [0; 4];
    link.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

/// El encierro de un proceso: no puede arrancar otros, y Windows lo termina en cuanto se suelta lo que
/// se devuelve, también si el navegador se cierra de golpe.
fn job() -> Result<WinHandle, WinError> {
    unsafe {
        let job = WinHandle::new(CreateJobObjectW(None, None)?);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.ActiveProcessLimit = 1;
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS |
            JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION |
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job.as_raw(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            mem::size_of_val(&limits) as u32,
        )?;
        // Ni el portapapeles, ni las ventanas de otros programas, ni los ajustes de Windows.
        let interface = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP |
                JOB_OBJECT_UILIMIT_DISPLAYSETTINGS |
                JOB_OBJECT_UILIMIT_EXITWINDOWS |
                JOB_OBJECT_UILIMIT_GLOBALATOMS |
                JOB_OBJECT_UILIMIT_HANDLES |
                JOB_OBJECT_UILIMIT_READCLIPBOARD |
                JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS |
                JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
        };
        SetInformationJobObject(
            job.as_raw(),
            JobObjectBasicUIRestrictions,
            (&raw const interface).cast(),
            mem::size_of_val(&interface) as u32,
        )?;
        Ok(job)
    }
}

// Está documentada, pero el paquete `windows` no la trae.
#[link(name = "kernelbase", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateAppContainerToken(
        token: HANDLE,
        capabilities: *const SECURITY_CAPABILITIES,
        created: *mut HANDLE,
    ) -> BOOL;
}

/// La credencial de un contenedor de aplicación de Windows, con una identidad al azar que no tiene
/// nadie más. Un proceso que nace con ella solo puede abrir lo que Windows permite a todas las
/// aplicaciones encerradas, como sus propias librerías y tipos de letra: ni los archivos del usuario,
/// ni la red, ni otros procesos, tampoco los de otras páginas.
///
/// `CreateProcessW` también los crea, pero exige registrar antes cada uno en el equipo.
fn app_container() -> Result<WinHandle, WinError> {
    // S-1-15-2-… y siete números, que en una aplicación normal salen de su nombre.
    let authority = SID_IDENTIFIER_AUTHORITY {
        Value: [0, 0, 0, 0, 0, 15],
    };
    let random = [Uuid::new_v4().as_u128(), Uuid::new_v4().as_u128()];
    let part = |index: usize| (random[index / 4] >> (32 * (index % 4))) as u32;
    unsafe {
        let mut own = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut own)?;
        let own = WinHandle::new(own);
        let mut package = PSID::default();
        AllocateAndInitializeSid(
            &authority,
            8,
            2,
            part(0),
            part(1),
            part(2),
            part(3),
            part(4),
            part(5),
            part(6),
            &mut package,
        )?;
        let capabilities = SECURITY_CAPABILITIES {
            AppContainerSid: package,
            ..Default::default()
        };
        let mut token = HANDLE::default();
        let created = CreateAppContainerToken(own.as_raw(), &capabilities, &mut token).ok();
        FreeSid(package);
        created?;
        Ok(WinHandle::new(token))
    }
}

/// Protecciones que Windows aplica desde la primera instrucción. Son las
/// `PROCESS_CREATION_MITIGATION_POLICY_*_ALWAYS_ON` de `winbase.h`.
static MITIGATIONS: u64 = 1 << 12 | // Termina si se estropea la memoria dinámica.
    1 << 16 | // Direcciones al azar, también las de abajo arriba…
    1 << 20 | // …y con todo el espacio de 64 bits.
    1 << 32 | // Sin las DLL que se inyectan con ganchos antiguos.
    1 << 48 | // El núcleo no lee tipos de letra que no sean de Windows.
    1 << 52 | // Sin DLL de otros equipos…
    1 << 56 | // …ni de carpetas de baja integridad…
    1 << 60; // …y primero las de System32.

/// Lo que un proceso encerrado conserva de las variables del navegador. Entre las demás puede haber
/// claves, y dicen quién usa el equipo.
fn is_harmless(variable: &OsStr) -> bool {
    const NAMES: [&str; 12] = [
        "SystemRoot",
        "SystemDrive",
        "windir",
        "ProgramData",
        "ProgramFiles",
        "CommonProgramFiles",
        "ProgramFiles(x86)",
        "CommonProgramFiles(x86)",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
        "RUST_LOG",
        "RUST_BACKTRACE",
    ];
    NAMES.iter().any(|name| variable.eq_ignore_ascii_case(name))
}

/// Atiende a una página hasta que cierra su enlace, que es cuando termina. Se queda en un hilo propio,
/// así que si manda algo que no se entiende o que se atasca, solo se perjudica a sí misma.
fn serve(mut link: File, page: &WinHandle) -> io::Result<()> {
    loop {
        let mut operation = [0];
        link.read_exact(&mut operation)?;
        let count = read_u32(&mut link)? as usize;
        if count > MAX_ITEMS {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let item_size = match operation[0] {
            DEPOSIT => 1 + mem::size_of::<u64>(),
            REDEEM => 1 + mem::size_of::<Token>(),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        let mut items = vec![0; count * item_size];
        link.read_exact(&mut items)?;
        let items = items
            .chunks_exact(item_size)
            .map(|item| Ok((Kind::from_byte(item[0])?, &item[1..])))
            .collect::<io::Result<Vec<_>>>()?;

        let result = if operation[0] == DEPOSIT {
            deposit_from_page(page, &items)
        } else {
            redeem_for_page(page, &items)
        };
        let reply = match result {
            Ok(mut reply) => {
                reply.splice(0..0, 0u32.to_le_bytes());
                reply
            },
            Err(error) => {
                // Nunca 0, que significaría lo contrario.
                let code = error.code().0.min(-1);
                code.to_le_bytes().to_vec()
            },
        };
        link.write_all(&reply)?;
    }
}

fn deposit_from_page(page: &WinHandle, items: &[(Kind, &[u8])]) -> Result<Vec<u8>, WinError> {
    let handles: Vec<_> = items
        .iter()
        .map(|(kind, value)| {
            (*kind, HANDLE(u64::from_le_bytes((*value).try_into().unwrap()) as _))
        })
        .collect();
    let items = collect(page, &handles)?;
    // Que lo que dice ser un canal lo sea. La memoria se comprueba al abrirla.
    for (kind, handle) in &items {
        if *kind == Kind::Channel && unsafe { GetFileType(handle.as_raw()) } != FILE_TYPE_PIPE {
            return Err(ERROR_INVALID_HANDLE.into());
        }
    }
    Ok(store(items).concat())
}

fn redeem_for_page(page: &WinHandle, items: &[(Kind, &[u8])]) -> Result<Vec<u8>, WinError> {
    let tokens: Vec<_> =
        items.iter().map(|(kind, token)| (*kind, (*token).try_into().unwrap())).collect();
    let mut reply = Vec::with_capacity(tokens.len() * 8);
    for mut handle in withdraw(&tokens)? {
        let same = (0, DUPLICATE_SAME_ACCESS);
        let moved = transfer(&CURRENT_PROCESS_HANDLE, handle.take_raw(), page, same)?;
        reply.extend_from_slice(&(moved.0 as u64).to_le_bytes());
    }
    Ok(reply)
}

/// Una tubería que se puede leer y escribir por los dos extremos. No la encuentra nadie por su nombre:
/// admite una sola conexión, que se hace aquí mismo.
fn link_pair() -> Result<(File, File), WinError> {
    let name = make_pipe_name(&make_pipe_id());
    let name = PCSTR::from_raw(name.as_ptr() as *const u8);
    unsafe {
        let ours = CreateNamedPipeA(
            name,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            None,
        )?;
        let ours = File::from_raw_handle(ours.0);
        let theirs = CreateFileA(
            name,
            FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0,
            FILE_SHARE_MODE(0),
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )?;
        Ok((ours, File::from_raw_handle(theirs.0)))
    }
}

/// El proceso de una página.
pub struct Child {
    process: WinHandle,
    id: u32,
}

impl Child {
    pub fn id(&self) -> u32 {
        self.id
    }

    /// Espera a que termine.
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        let mut code = 0;
        unsafe {
            WaitForSingleObject(self.process.as_raw(), INFINITE);
            GetExitCodeProcess(self.process.as_raw(), &mut code)?;
        }
        Ok(ExitStatus::from_raw(code))
    }

    /// Espera a que termine solo durante `patience`. Después lo termina.
    pub fn wait_or_kill(&mut self, patience: Duration) -> io::Result<ExitStatus> {
        let patience = patience.as_millis().try_into().unwrap_or(INFINITE);
        if unsafe { WaitForSingleObject(self.process.as_raw(), patience) } == WAIT_TIMEOUT {
            self.kill()?;
        }
        self.wait()
    }

    pub fn kill(&mut self) -> io::Result<()> {
        Ok(unsafe { TerminateProcess(self.process.as_raw(), 1) }?)
    }
}

/// Los argumentos en una sola línea, como los separa luego el programa que los recibe.
fn command_line(command: &Command) -> Vec<u16> {
    let mut line = vec![];
    for argument in iter::once(command.get_program()).chain(command.get_args()) {
        line.push(b'"' as u16);
        let mut backslashes = 0;
        for unit in argument.encode_wide().filter(|unit| *unit != 0) {
            if unit == b'"' as u16 {
                // Las barras de delante y las propias comillas se escriben con otra barra.
                line.extend(iter::repeat_n(b'\\' as u16, backslashes + 1));
            }
            backslashes = if unit == b'\\' as u16 { backslashes + 1 } else { 0 };
            line.push(unit);
        }
        line.extend(iter::repeat_n(b'\\' as u16, backslashes));
        line.extend([b'"' as u16, b' ' as u16]);
    }
    line.push(0);
    line
}

/// Las variables de este proceso con los cambios que pide `command`.
fn environment(command: &Command, confined: bool) -> Vec<u16> {
    let mut variables: Vec<_> =
        env::vars_os().filter(|(name, _)| !confined || is_harmless(name)).collect();
    for (name, value) in command.get_envs() {
        variables.retain(|(other, _)| !other.eq_ignore_ascii_case(name));
        variables.extend(value.map(|value| (name.to_owned(), value.to_owned())));
    }
    let mut block = vec![];
    for (name, value) in variables {
        block.extend(name.encode_wide().chain([b'=' as u16]).chain(value.encode_wide()));
        block.push(0);
    }
    block.push(0);
    block
}

/// Crea el proceso, ya encerrado y sin más accesos que `link` y la salida de errores. Lo normal en
/// Windows es que reciba todo lo que el navegador tenga abierto como heredable, y ahí puede haber de
/// todo: también lo que el navegador heredó de quien lo arrancó.
fn create(
    command: &Command,
    link: &File,
    job: &WinHandle,
    container: Option<&WinHandle>,
) -> Result<Child, WinError> {
    let inheritable = |handle| -> Result<WinHandle, WinError> {
        let current = CURRENT_PROCESS_HANDLE.as_raw();
        let mut copy = INVALID_HANDLE_VALUE;
        unsafe {
            DuplicateHandle(current, handle, current, &mut copy, 0, true, DUPLICATE_SAME_ACCESS)?;
        }
        Ok(WinHandle::new(copy))
    };
    let link = inheritable(HANDLE(link.as_raw_handle()))?;
    // Un programa de ventanas puede no tenerla.
    let errors = unsafe { GetStdHandle(STD_ERROR_HANDLE) }.and_then(inheritable).ok();
    let handles: Vec<_> = iter::once(&link).chain(&errors).map(|handle| handle.as_raw()).collect();
    let jobs = [job.as_raw()];

    let program: Vec<_> = command.get_program().encode_wide().chain([0]).collect();
    let mut line = command_line(command);
    // La del navegador puede ser una carpeta que el proceso no pueda abrir. Esta la leen todos.
    let folder = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let folder: Vec<_> = folder.encode_wide().chain([0]).collect();
    let environment = environment(command, container.is_some());
    let mut created = PROCESS_INFORMATION::default();
    unsafe {
        let mut size = 0;
        // La primera vez falla siempre: solo dice cuánto ocupa.
        let _ = InitializeProcThreadAttributeList(None, 3, None, &mut size);
        let mut attributes = vec![0usize; size.div_ceil(mem::size_of::<usize>())];
        let attributes = LPPROC_THREAD_ATTRIBUTE_LIST(attributes.as_mut_ptr().cast());
        InitializeProcThreadAttributeList(Some(attributes), 3, None, &mut size)?;
        let set = |attribute: u32, value: *const c_void, size: usize| {
            UpdateProcThreadAttribute(attributes, 0, attribute as usize, Some(value), size, None, None)
        };
        let handles_size = mem::size_of_val(&*handles);
        let result = set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles.as_ptr().cast(), handles_size)
            .and_then(|_| {
                let size = mem::size_of_val(&jobs);
                set(PROC_THREAD_ATTRIBUTE_JOB_LIST, jobs.as_ptr().cast(), size)
            })
            .and_then(|_| {
                if container.is_none() {
                    return Ok(());
                }
                let value = (&raw const MITIGATIONS).cast();
                set(PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, value, mem::size_of::<u64>())
            })
            .and_then(|_| {
                let startup = STARTUPINFOEXW {
                    StartupInfo: STARTUPINFOW {
                        cb: mem::size_of::<STARTUPINFOEXW>() as u32,
                        dwFlags: STARTF_USESTDHANDLES,
                        hStdInput: link.as_raw(),
                        hStdError: errors.as_ref().map_or_else(HANDLE::default, WinHandle::as_raw),
                        ..Default::default()
                    },
                    lpAttributeList: attributes,
                };
                let program = PCWSTR(program.as_ptr());
                let line = Some(PWSTR(line.as_mut_ptr()));
                let flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT;
                let environment = Some(environment.as_ptr().cast());
                let folder = PCWSTR(folder.as_ptr());
                let startup = &startup.StartupInfo;
                let created = &mut created;
                match container.map(WinHandle::as_raw) {
                    None => CreateProcessW(
                        program, line, None, None, true, flags, environment, folder, startup,
                        created,
                    ),
                    token => CreateProcessAsUserW(
                        token, program, line, None, None, true, flags, environment, folder,
                        startup, created,
                    ),
                }
            });
        DeleteProcThreadAttributeList(attributes);
        result?;
    }
    drop(WinHandle::new(created.hThread));
    Ok(Child {
        process: WinHandle::new(created.hProcess),
        id: created.dwProcessId,
    })
}

/// Arranca el proceso de una página y devuelve el canal para hablarle. La página llama a
/// [`join_parent`] antes que a ninguna otra cosa de esta librería.
///
/// De `command` cuentan el programa, los argumentos y las variables de entorno. La entrada estándar es
/// el enlace con el navegador, y no hay salida estándar. Con `confined`, la página nace encerrada (ver
/// [`app_container`]) y solo recibe las variables de [`is_harmless`] y las que añada `command`.
pub fn spawn_child(command: &Command, confined: bool) -> io::Result<(Child, OsIpcSender)> {
    let (mut ours, theirs) = link_pair()?;
    let (sender, receiver) = super::channel()?;
    let job = job()?;
    let container = confined.then(app_container).transpose()?;
    let child = create(command, &theirs, &job, container.as_ref())?;
    // El extremo de la página se suelta aquí, para saber que ha terminado cuando lo suelte ella.
    drop(theirs);

    // Si algo falla a partir de aquí, al soltar `job` Windows termina el proceso.
    let mut page = INVALID_HANDLE_VALUE;
    unsafe {
        DuplicateHandle(
            CURRENT_PROCESS_HANDLE.as_raw(),
            child.process.as_raw(),
            CURRENT_PROCESS_HANDLE.as_raw(),
            &mut page,
            PROCESS_DUP_HANDLE.0,
            false,
            Default::default(),
        )?;
    }
    let page = WinHandle::new(page);
    let first = receiver.reader.into_inner().handle.take().take_raw();
    let first = transfer(&CURRENT_PROCESS_HANDLE, first, &page, (0, DUPLICATE_SAME_ACCESS))?;
    ours.write_all(&(first.0 as u64).to_le_bytes())?;
    thread::Builder::new().name("ipc-broker".into()).spawn(move || {
        let _job = job;
        let _ = serve(ours, &page);
    })?;
    Ok((child, sender))
}

/// En el proceso de una página: toma el enlace con el navegador y devuelve el canal por el que este le
/// habla. Desde aquí, todo lo que mande o reciba pasa por él.
pub fn join_parent() -> io::Result<OsIpcReceiver> {
    let mut link = unsafe {
        let link = GetStdHandle(STD_INPUT_HANDLE)?;
        // Que nadie más lo lea ni lo herede.
        SetStdHandle(STD_INPUT_HANDLE, HANDLE::default())?;
        SetHandleInformation(link, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0))?;
        File::from_raw_handle(link.0)
    };
    let mut first = [0; 8];
    link.read_exact(&mut first)?;
    LINK.set(Mutex::new(link)).map_err(|_| io::Error::from(io::ErrorKind::AlreadyExists))?;
    let first = HANDLE(u64::from_le_bytes(first) as _);
    Ok(OsIpcReceiver::from_handle(WinHandle::new(first)))
}
