//! Cambio local de Oxido: el reparto de accesos que hace el navegador (ver broker.rs). Las de la
//! librería original probaban cómo se abría el otro proceso, y ya no se hace.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{
    SetHandleInformation, ERROR_ACCESS_DENIED, ERROR_NOT_FOUND, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0,
};
use windows::Win32::System::Memory::FILE_MAP_WRITE;
use windows::Win32::System::Threading::{
    GetProcessHandleCount, OpenProcess, WaitForSingleObject,
    PROCESS_CREATE_THREAD, PROCESS_DUP_HANDLE, PROCESS_SYNCHRONIZE, PROCESS_VM_READ,
    PROCESS_VM_WRITE,
};

use super::*;
use crate::ipc::{self, IpcReceiver, IpcSender, IpcSharedMemory};

fn handles() -> u32 {
    let mut count = 0;
    unsafe { GetProcessHandleCount(CURRENT_PROCESS_HANDLE.as_raw(), &mut count).unwrap() };
    count
}

/// Arranca este mismo programa de pruebas como página encerrada, solo con la prueba `name`.
fn page<T: Serialize>(name: &str) -> (Child, IpcSender<T>) {
    let mut command = Command::new(env::current_exe().unwrap());
    command.args([name, "--exact", "--nocapture"]).env("PAGE", name);
    ipc::spawn_child(&command, true).unwrap()
}

fn is_page(name: &str) -> bool {
    env::var("PAGE").is_ok_and(|page| page == name)
}

fn finish(mut child: Child) {
    assert!(child.wait().unwrap().success());
}

/// Lo que serviría para leer otro proceso, manejarlo o quitarle sus accesos.
fn assert_out_of_reach(process: u32) {
    let rights = [PROCESS_DUP_HANDLE, PROCESS_VM_READ, PROCESS_VM_WRITE, PROCESS_CREATE_THREAD];
    for right in rights {
        let denied = unsafe { OpenProcess(right, false, process) }.unwrap_err();
        assert_eq!(denied.code(), ERROR_ACCESS_DENIED.to_hresult(), "{right:?}");
    }
}

#[test]
fn nothing_is_left_open() {
    let (tx, rx) = ipc::channel::<(IpcSharedMemory, IpcSender<u32>, Vec<u8>)>().unwrap();
    let round = |size| {
        let (inner_tx, inner_rx) = ipc::channel::<u32>().unwrap();
        // En otro hilo, porque lo que no cabe en la tubería espera a que alguien lo lea.
        let tx = tx.clone();
        let sender = thread::spawn(move || {
            tx.send((IpcSharedMemory::from_byte(7, 100), inner_tx, vec![1; size])).unwrap()
        });
        let (memory, inner_tx, data) = rx.recv().unwrap();
        sender.join().unwrap();
        assert_eq!((memory.len(), data.len()), (100, size));
        inner_tx.send(5).unwrap();
        assert_eq!(inner_rx.recv().unwrap(), 5);
        // Si quedara una copia guardada, el canal no se cerraría nunca.
        drop(inner_tx);
        assert!(matches!(inner_rx.recv(), Err(crate::IpcError::Disconnected)));
    };
    round(10);
    let before = handles();
    for i in 0..400 {
        round(if i % 2 == 0 { 10 } else { 200_000 });
    }
    // Las demás pruebas abren y cierran los suyos a la vez. Antes quedaban al menos tres por vuelta.
    assert!(handles() < before + 200, "{before} -> {}", handles());
}

#[test]
fn a_token_works_once_and_only_for_what_it_is() {
    let event = || WinHandle::new(unsafe { CreateEventA(None, false, false, None).unwrap() });
    let token = broker::deposit(vec![(Kind::Channel, event())]).unwrap()[0];
    let missing = |kind, token| {
        let error = broker::redeem(&[(kind, token)]).err().unwrap();
        assert_eq!(error.code(), ERROR_NOT_FOUND.to_hresult());
    };
    missing(Kind::Channel, [0; 16]);
    assert_eq!(broker::redeem(&[(Kind::Channel, token)]).unwrap().len(), 1);
    missing(Kind::Channel, token);
    let token = broker::deposit(vec![(Kind::Channel, event())]).unwrap()[0];
    missing(Kind::Memory, token);
}

#[derive(Serialize, Deserialize)]
struct Parts {
    memory: IpcSharedMemory,
    reply: IpcSender<Parts>,
    data: Vec<u8>,
}

/// Una página que no puede abrir el navegador manda y recibe de todo, en los dos sentidos.
#[test]
fn a_page_without_permissions_can_talk() {
    const NAME: &str = "platform::windows::tests::a_page_without_permissions_can_talk";
    if is_page(NAME) {
        let rx: IpcReceiver<(u32, Parts)> = ipc::join_parent().unwrap();
        let (browser, first) = rx.recv().unwrap();
        assert_out_of_reach(browser);
        // Tampoco puede arrancar otros.
        assert!(Command::new(env::current_exe().unwrap()).spawn().is_err());

        assert!(first.memory.iter().all(|byte| *byte == 3));
        assert_eq!(first.data.len(), 300_000);
        // Canales creados en la página: el navegador no los conoce hasta que los recibe.
        let (reply, back) = ipc::channel().unwrap();
        let memory = IpcSharedMemory::from_byte(4, 70_000);
        first.reply.send(Parts { memory, reply, data: vec![9; 300_000] }).unwrap();
        let last = back.recv().unwrap();
        assert!(last.memory.iter().all(|byte| *byte == 5) && last.data.is_empty());
        std::process::exit(0);
    }
    let (child, tx) = page::<(u32, Parts)>(NAME);
    let (reply, back) = ipc::channel::<Parts>().unwrap();
    let memory = IpcSharedMemory::from_byte(3, 70_000);
    tx.send((std::process::id(), Parts { memory, reply, data: vec![8; 300_000] })).unwrap();
    let answer = back.recv().unwrap();
    assert!(answer.memory.iter().all(|byte| *byte == 4));
    assert_eq!(answer.data, vec![9; 300_000]);
    let (reply, _back) = ipc::channel().unwrap();
    let memory = IpcSharedMemory::from_byte(5, 10);
    answer.reply.send(Parts { memory, reply, data: vec![] }).unwrap();
    finish(child);
}

/// Dos páginas se hablan por un canal que solo conocen ellas, sin poder abrirse la una a la otra.
#[test]
fn two_pages_can_talk() {
    const NAME: &str = "platform::windows::tests::two_pages_can_talk";
    type Start = (u32, Option<IpcSender<Parts>>, Option<IpcReceiver<Parts>>);
    if is_page(NAME) {
        let rx: IpcReceiver<Start> = ipc::join_parent().unwrap();
        let parts = |byte, size| {
            let (reply, back) = ipc::channel().unwrap();
            let memory = IpcSharedMemory::from_byte(byte, 5000);
            (Parts { memory, reply, data: vec![byte; size] }, back)
        };
        let (page, tx, rx) = rx.recv().unwrap();
        assert_out_of_reach(page);
        match (tx, rx) {
            (Some(other), None) => {
                let (parts, back) = parts(1, 200_000);
                other.send(parts).unwrap();
                assert!(back.recv().unwrap().memory.iter().all(|byte| *byte == 2));
            },
            (None, Some(other)) => {
                let received = other.recv().unwrap();
                assert!(received.memory.iter().all(|byte| *byte == 1));
                assert_eq!(received.data, vec![1; 200_000]);
                received.reply.send(parts(2, 0).0).unwrap();
            },
            _ => unreachable!(),
        }
        std::process::exit(0);
    }
    let (one, to_one) = page::<Start>(NAME);
    let (two, to_two) = page::<Start>(NAME);
    let (tx, rx) = ipc::channel().unwrap();
    to_one.send((two.id(), Some(tx), None)).unwrap();
    to_two.send((one.id(), None, Some(rx))).unwrap();
    finish(one);
    finish(two);
}

/// Lo que intentaría una página manipulada con lo único que tiene: su enlace.
#[test]
fn a_page_cannot_take_what_is_not_its_own() {
    const NAME: &str = "platform::windows::tests::a_page_cannot_take_what_is_not_its_own";
    if is_page(NAME) {
        let rx: IpcReceiver<IpcSender<u32>> = ipc::join_parent().unwrap();
        let reply = rx.recv().unwrap();
        // El propio proceso y su hilo, nada, y un número cualquiera.
        for value in [-1isize, -2, 0, 0x7fff_fffc] {
            let handle = WinHandle::new(HANDLE(value as _));
            assert!(broker::deposit(vec![(Kind::Channel, handle)]).is_err(), "{value}");
        }
        // Algo suyo que no es lo que dice.
        for kind in [Kind::Channel, Kind::Memory] {
            let event = WinHandle::new(unsafe { CreateEventA(None, false, false, None).unwrap() });
            let tokens = broker::deposit(vec![(kind, event)]);
            assert!(kind == Kind::Memory || tokens.is_err());
        }
        assert!(broker::redeem(&[(Kind::Channel, [7; 16])]).is_err());
        // Y después de todo eso el navegador le sigue atendiendo.
        let (tx, rx) = ipc::channel::<u32>().unwrap();
        tx.send(1).unwrap();
        reply.send(rx.recv().unwrap()).unwrap();
        std::process::exit(0);
    }
    let (child, tx) = page::<IpcSender<u32>>(NAME);
    let (reply, back) = ipc::channel().unwrap();
    tx.send(reply).unwrap();
    assert_eq!(back.recv().unwrap(), 1);
    finish(child);
}

/// Lo que el navegador tiene abierto como heredable no llega a sus páginas.
#[test]
fn a_page_inherits_nothing() {
    const NAME: &str = "platform::windows::tests::a_page_inherits_nothing";
    if is_page(NAME) {
        let rx: IpcReceiver<u32> = ipc::join_parent().unwrap();
        assert_eq!(rx.recv().unwrap(), 1);
        std::process::exit(0);
    }
    let (mut reader, writer) = std::io::pipe().unwrap();
    let handle = HANDLE(writer.as_raw_handle());
    unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).unwrap() };
    let (child, tx) = page::<u32>(NAME);
    drop(writer);
    // Si la página tuviera el otro extremo, la lectura no terminaría mientras siguiera abierta.
    let (done, finished) = mpsc::channel();
    thread::spawn(move || done.send(reader.read(&mut [0]).unwrap()));
    assert_eq!(finished.recv_timeout(Duration::from_secs(10)), Ok(0));
    tx.send(1).unwrap();
    finish(child);
}

/// Ni los archivos del usuario, ni la red, ni lo que cuentan las variables de entorno.
#[test]
fn a_confined_page_sees_nothing_of_the_user() {
    const NAME: &str = "platform::windows::tests::a_confined_page_sees_nothing_of_the_user";
    if is_page(NAME) {
        let rx: IpcReceiver<(PathBuf, Option<SocketAddr>)> = ipc::join_parent().unwrap();
        let (file, server) = rx.recv().unwrap();
        let denied = io::ErrorKind::PermissionDenied;
        assert_eq!(std::fs::read(&file).unwrap_err().kind(), denied);
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap_err().kind(), denied);
        assert_eq!(std::fs::write(&file, "").unwrap_err().kind(), denied);
        let folder = env::var("SystemRoot").unwrap();
        assert!(std::fs::write(format!(r"{folder}\Temp\rustnav-{}", Uuid::new_v4()), "").is_err());
        if let Some(server) = server {
            assert!(TcpStream::connect_timeout(&server, Duration::from_secs(2)).is_err());
        }
        assert_eq!(env::var_os("USERPROFILE").or(env::var_os("PATH")), None);
        // Lo que sí: las librerías y los tipos de letra de Windows.
        assert!(std::fs::read(format!(r"{folder}\Fonts\arial.ttf")).is_ok());
        std::process::exit(0);
    }
    let file = env::temp_dir().join(format!("rustnav-{}.txt", Uuid::new_v4()));
    std::fs::write(&file, "privado").unwrap();
    // La dirección de este equipo en su red, si tiene. A 127.0.0.1 sí se llega en algunos equipos.
    let address = UdpSocket::bind("0.0.0.0:0").and_then(|socket| {
        socket.connect("192.0.2.1:9")?;
        socket.local_addr()
    });
    let server = address.ok().and_then(|address| TcpListener::bind((address.ip(), 0)).ok());
    let address = server.as_ref().map(|server| server.local_addr().unwrap());
    let (child, tx) = page::<(PathBuf, Option<SocketAddr>)>(NAME);
    tx.send((file.clone(), address)).unwrap();
    finish(child);
    assert_eq!(std::fs::read(&file).unwrap(), b"privado");
    std::fs::remove_file(file).unwrap();
}

#[test]
fn arguments_arrive_as_they_were() {
    const NAME: &str = "platform::windows::tests::arguments_arrive_as_they_were";
    let sent = ["con espacio", "", r"C:\ruta\", r#"a\"b\\"c"#, "ñ=1&2"];
    if is_page(NAME) {
        let rx: IpcReceiver<IpcSender<(Vec<String>, String)>> = ipc::join_parent().unwrap();
        let arguments = env::args().skip_while(|argument| argument != "--").skip(1).collect();
        rx.recv().unwrap().send((arguments, env::var("VALOR").unwrap())).unwrap();
        std::process::exit(0);
    }
    let mut command = Command::new(env::current_exe().unwrap());
    command.args([NAME, "--exact", "--nocapture", "--"]).args(sent);
    command.env("PAGE", NAME).env("VALOR", "á = b");
    let (child, tx) = ipc::spawn_child(&command, false).unwrap();
    let (reply, back) = ipc::channel::<(Vec<String>, String)>().unwrap();
    tx.send(reply).unwrap();
    let (arguments, value) = back.recv().unwrap();
    assert_eq!((arguments, value.as_str()), (sent.map(String::from).to_vec(), "á = b"));
    finish(child);
}

/// Si el navegador se cierra de golpe, sus páginas no se quedan vivas.
#[test]
fn a_page_does_not_outlive_the_browser() {
    const NAME: &str = "platform::windows::tests::a_page_does_not_outlive_the_browser";
    if is_page(NAME) {
        let _rx: IpcReceiver<u32> = ipc::join_parent().unwrap();
        thread::sleep(Duration::from_secs(60));
        std::process::exit(0);
    }
    if env::var_os("BROWSER").is_some() {
        let (child, _tx) = page::<u32>(NAME);
        println!("PAGINA={}=", child.id());
        std::process::abort();
    }
    let output = Command::new(env::current_exe().unwrap())
        .args([NAME, "--exact", "--nocapture"])
        .env("BROWSER", "1")
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&output.stdout);
    let page = output.split('=').nth(1).unwrap().parse().unwrap();
    // Su número ya no existe, o se espera a que acabe de cerrarse.
    if let Ok(page) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, page) } {
        assert_eq!(unsafe { WaitForSingleObject(page, 10_000) }, WAIT_OBJECT_0);
    }
}

#[test]
fn received_memory_cannot_be_written() {
    let (tx, rx) = channel().unwrap();
    let memory = OsIpcSharedMemory::from_byte(1, 100);
    tx.send(&[], vec![], vec![memory.clone()]).unwrap();
    let mut received = rx.recv().unwrap().os_ipc_shared_memory_regions.remove(0);

    let mut handle = INVALID_HANDLE_VALUE;
    let result = unsafe {
        let current = CURRENT_PROCESS_HANDLE.as_raw();
        let options = Default::default();
        let source = received.handle.as_raw();
        DuplicateHandle(current, source, current, &mut handle, FILE_MAP_WRITE.0, false, options)
    };
    assert_eq!(result.unwrap_err().code(), ERROR_ACCESS_DENIED.to_hresult());

    // Quien quiere cambiarla se queda con su propia copia.
    unsafe { received.deref_mut()[0] = 2 };
    assert_eq!((received[0], received[1], received.len()), (2, 1, 100));
    assert_eq!(memory[0], 1);
}

/// Un canal que manda basura se cierra; los demás del mismo grupo siguen.
#[test]
fn a_broken_message_closes_only_its_channel() {
    let raw = |bytes: &[u8]| {
        let (mut tx, rx) = channel().unwrap();
        let mut pipe = unsafe { std::fs::File::from_raw_handle(tx.handle.take_raw().0) };
        pipe.write_all(bytes).unwrap();
        (pipe, rx)
    };
    let oob = |oob: &OutOfBandMessage| {
        let oob = postcard::to_allocvec(oob).unwrap();
        [&0u32.to_le_bytes()[..], &(oob.len() as u32).to_le_bytes(), &oob].concat()
    };
    let memory = || {
        let mut memory = OsIpcSharedMemory::from_byte(1, 100);
        broker::deposit(vec![(Kind::Memory, memory.handle.take())]).unwrap()[0]
    };
    let nothing = || OutOfBandMessage {
        channels: vec![],
        shmems: vec![],
        big_data_receiver: None,
    };
    let broken = [
        // Un tamaño imposible, algo que no se entiende y un resguardo inventado.
        [0xffu8; 8].to_vec(),
        [&0u32.to_le_bytes()[..], &3u32.to_le_bytes(), &[0xff; 3]].concat(),
        oob(&OutOfBandMessage { channels: vec![[7; 16]], ..nothing() }),
        // Memoria más corta de lo que dice.
        oob(&OutOfBandMessage { shmems: vec![(memory(), 1 << 20)], ..nothing() }),
    ];
    let mut set = OsIpcReceiverSet::new().unwrap();
    let mut pipes = vec![];
    let mut ids = vec![];
    for bytes in &broken {
        let (pipe, rx) = raw(bytes);
        pipes.push(pipe);
        ids.push(set.add(rx).unwrap());
    }
    let (tx, rx) = channel().unwrap();
    let good = set.add(rx).unwrap();
    let mut closed = vec![];
    while closed.len() < ids.len() {
        for result in set.select().unwrap() {
            match result {
                OsIpcSelectionResult::ChannelClosed(id) => closed.push(id),
                OsIpcSelectionResult::DataReceived(..) => panic!("no debía llegar nada"),
            }
        }
    }
    closed.sort();
    assert_eq!(closed, ids);
    tx.send(b"hola", vec![], vec![]).unwrap();
    let (id, message) = set.select().unwrap().remove(0).unwrap();
    assert_eq!((id, &message.data[..]), (good, &b"hola"[..]));
}

/// Al soltar un grupo pueden estar llegando mensajes: unas lecturas ya han terminado y otras no.
#[test]
fn a_set_can_be_dropped_while_messages_arrive() {
    for _ in 0..20 {
        let mut set = OsIpcReceiverSet::new().unwrap();
        let senders: Vec<_> = (0..20)
            .map(|_| {
                let (tx, rx) = channel().unwrap();
                set.add(rx).unwrap();
                tx
            })
            .collect();
        for tx in senders.iter().step_by(2) {
            tx.send(b"hola", vec![], vec![]).unwrap();
        }
        drop(set);
    }
}

/// Un mensaje que llega justo cuando se acaba el tiempo de espera se entrega la vez siguiente.
#[test]
fn a_timeout_does_not_lose_messages() {
    const COUNT: u32 = 3000;
    let (tx, rx) = channel().unwrap();
    let sender = thread::spawn(move || {
        for i in 0..COUNT {
            tx.send(&i.to_le_bytes(), vec![], vec![]).unwrap();
            // Alrededor de lo que se espera al otro lado.
            let start = std::time::Instant::now();
            while start.elapsed() < Duration::from_micros(900 + u64::from(i % 7) * 100) {
                std::hint::spin_loop();
            }
        }
    });
    let mut expected = 0;
    while expected < COUNT {
        match rx.try_recv_timeout(Duration::from_millis(1)) {
            Ok(message) => {
                assert_eq!(message.data, expected.to_le_bytes());
                expected += 1;
            },
            Err(WinIpcError::NoData) => {},
            Err(error) => panic!("{error:?} tras {expected}"),
        }
    }
    sender.join().unwrap();
}
