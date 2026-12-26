//! Órdenes que la interfaz o el teclado piden a la ventana.

use url::Url;

use crate::descargas::Oferta;
use crate::pestana::Contenido;

pub enum Accion {
    NuevaPestana,
    CerrarPestana(u64),
    CerrarOtras(u64),
    CerrarSiguientes(u64),
    ReabrirPestana,
    /// Reabre una de las cerradas, por su posición en la lista.
    ReabrirCerrada(usize),
    Fijar(u64),
    BuscarPestanas,
    /// Baja ahora las listas de filtros.
    ActualizarFiltros,
    AlternarVerticales,
    Seleccionar(u64),
    SeleccionarIndice(usize),
    SiguientePestana(i32),
    Mover { id: u64, destino: usize },
    Duplicar(u64),
    /// Texto escrito en la barra de direcciones.
    Ir(String),
    Abrir { url: Url, en_nueva: bool },
    Atras,
    Adelante,
    Recargar,
    /// El usuario acepta abrir esta dirección sin cifrar.
    AbrirSinCifrar(Url),
    Inicio,
    MostrarPagina(Contenido),
    EnfocarDireccion,
    /// Se cerró el campo sin elegir nada: el teclado vuelve a la página.
    VolverALaPagina,
    AlternarMarcador,
    AlternarBarraMarcadores,
    /// Enciende o apaga el escudo solo en este sitio.
    AlternarEscudo(String),
    /// Borra cookies y datos guardados por un sitio.
    BorrarSitio(String),
    Zoom(f32),
    ZoomNormal,
    PantallaCompleta,
    AbrirBusqueda,
    BuscarSiguiente(i32),
    CerrarBusqueda,
    CapturaPantalla,
    Imprimir,
    CancelarImpresion,
    VerCodigo,
    GuardarPagina,
    Descargar(Url),
    /// El usuario aceptó una descarga que necesitaba su permiso.
    DescargaConfirmada(Oferta),
    BorrarDatos { historial: bool, cookies: bool, cache: bool },
    NuevaVentana,
    VentanaPrivada,
    CerrarVentana,
    ArrastrarVentana,
    Minimizar,
    Maximizar,
    MenuVentana,
    Salir,
}
