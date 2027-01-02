//! Visor de fotos y videos nativo: Direct2D, WIC y Media Foundation, sin bibliotecas externas.
#![windows_subsystem = "windows"]

mod acciones;
mod carga;
mod exportar;
mod extras;
mod files;
mod gfx;
mod media;
mod ui;

use std::cell::RefCell;
use std::collections::HashMap;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use ui::{Opcion, Zona};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::MF_MEDIA_ENGINE_EVENT_ERROR;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const ZOOM: f32 = 1.05; // tamaño de toda la interfaz
const RELOJ: usize = 1;
/// Temporizador de la presentación: una foto cada 4 s.
const PASE: usize = 3;

pub enum Contenido {
    Nada,
    Foto(media::Foto),
    /// Se está decodificando en el otro hilo.
    Cargando,
    Video(media::Video),
    Error(String),
}

pub struct App {
    ventana: HWND,
    pub archivo: Option<PathBuf>,
    pub bytes: Option<u64>,
    pub contenido: Contenido,
    /// Carpeta que se está explorando (`None`: la del archivo abierto).
    pub explorando: Option<PathBuf>,
    pub historial: files::Historial,
    pub carpetas: Vec<PathBuf>,
    pub archivos: Vec<PathBuf>,
    pub desplazamiento: usize,
    pub seguir: bool,
    pub paneles: bool,
    pub info: bool,
    pub recortando: bool,
    /// [x0, y0, x1, y1] de la selección, en fracciones de la foto como se ve.
    pub seleccion: Option<[f32; 4]>,
    /// Elegida en el menú: 0 libre, 1 original, 2 cuadrado, 3.. `files::PROPORCIONES`.
    pub proporcion: usize,
    pub menu_proporcion: bool,
    /// Menú de clic derecho abierto en este punto.
    pub menu: Option<POINT>,
    /// Dónde empezó el arrastre del marco, y cómo estaba.
    asidero: ((f32, f32), [f32; 4]),
    /// Dónde quedó dibujada la foto entera.
    pub vista: D2D_RECT_F,
    /// Fecha de modificación del archivo abierto, ya en el formato de Windows.
    pub fecha: String,
    pub completa: bool,
    /// Las fotos pequeñas se estiran hasta llenar la ventana.
    pub ampliar: bool,
    pub orden: files::Orden,
    /// Rutas enviadas a la Papelera, para deshacer.
    borrados: Vec<PathBuf>,
    /// Cámara, fecha de la toma y exposición; se lee al mostrar la información.
    pub toma: Option<[String; 3]>,
    /// El campo de "Renombrar", mientras está abierto.
    pub nombre_nuevo: Option<files::Campo>,
    pub repetir: bool,
    pub velocidad: f64,
    /// En presentación: si fue ella la que puso la pantalla completa.
    presentando: Option<bool>,
    /// El aviso de la primera vez sigue sin contestar.
    pub bienvenida: bool,
    pub maximizada: bool,
    pub zoom: f32,
    pub giro: f32,
    pub espejo: bool,
    /// El cuentagotas está puesto, y el color que hay bajo el ratón.
    pub cuentagotas: bool,
    pub color: Option<[u8; 3]>,
    /// La segunda foto cuando se compara: su archivo y su imagen.
    pub comparar: Option<(PathBuf, media::Foto)>,
    /// Los del video abierto, y si se muestran.
    pub subtitulos: Vec<extras::Subtitulo>,
    pub con_subtitulos: bool,
    /// El panel de atajos está abierto.
    pub atajos: bool,
    pub despl: (f32, f32),
    /// Zoom y desplazamiento de los que se viene deslizando, y desde cuándo.
    pub desde: Option<(f32, (f32, f32), Instant)>,
    cargador: carga::Cargador,
    pub cuadro: usize,
    /// La animación está detenida.
    pub pausada: bool,
    /// Cuándo toca el cuadro siguiente de una animación.
    toca: Instant,
    pub volumen: f64,
    pub silencio: bool,
    pub escala: f32,
    pub cabeza: f32,
    pub aspecto: files::Aspecto,
    idioma: &'static files::Textos,
    ruta_aspecto: Option<PathBuf>,
    json_aspecto: String,
    pub raton: (f32, f32),
    movido: Instant,
    arrastre: Option<Zona>,
    agarre: Option<(f32, f32)>,
    pub zonas: Vec<(D2D_RECT_F, Zona)>,
    pub area_lista: Option<D2D_RECT_F>,
    pub area_volumen: Option<D2D_RECT_F>,
    pub area_media: D2D_RECT_F,
    /// Cuánto se amplía la foto respecto a sus píxeles (1.0 = tamaño real).
    pub ampliacion: f32,
    pub pista_volumen: (f32, f32),
    pub pista_tiempo: (f32, f32),
    miniaturas: HashMap<PathBuf, Option<(ID2D1Bitmap1, u32, u32)>>,
    pedir: mpsc::Sender<PathBuf>,
    hechas: mpsc::Receiver<media::Miniatura>,
    serie: isize,
    posicion_guardada: WINDOWPLACEMENT,
}

/// Lo que hay que pedir a Windows fuera del préstamo del estado (envía mensajes al momento).
enum Accion {
    Minimizar,
    Predeterminado,
    Renombrar,
    GuardarGiro,
    Presentar,
    Maximizar,
    Cerrar,
    Completa,
    Eliminar,
    Copiar,
    Ubicacion,
    GuardarRecorte,
    Compartir,
    CopiarArchivo,
    AbrirCon,
    Fondo,
    Pegar,
    Imprimir,
    Deshacer,
    GuardarComo,
    CopiarColor,
    GuardarCuadro,
}

impl App {
    pub fn carpeta_visible(&self) -> Option<PathBuf> {
        self.explorando.clone().or_else(|| self.archivo.as_ref()?.parent().map(Path::to_path_buf))
    }

    /// El idioma de rustyfiles manda; sin él, el del lanzamiento o el de Windows.
    pub fn textos(&self) -> &'static files::Textos {
        self.aspecto.textos.unwrap_or(self.idioma)
    }

    pub fn posicion(&self) -> Option<usize> {
        let a = self.archivo.as_ref()?;
        self.archivos.iter().position(|p| p == a)
    }

    pub fn medidas(&self) -> (u32, u32) {
        match &self.contenido {
            Contenido::Foto(f) => (f.ancho, f.alto),
            Contenido::Video(v) => v.medidas(),
            _ => (0, 0),
        }
    }

    pub fn es_audio(&self) -> bool {
        matches!(&self.contenido, Contenido::Video(v) if v.es_audio())
    }

    /// Solo fotos fijas. El recorte y el fondo de pantalla vuelven a leer el archivo con Windows,
    /// que de serie no abre JPEG XL.
    pub fn puede_recortar(&self) -> bool {
        matches!(&self.contenido, Contenido::Foto(f) if !f.animada())
            // Windows no los escribe, y guardar sobre un RAW destruiría el negativo.
            && !self.archivo.as_ref().is_some_and(|p| {
                let e = files::extension(p);
                ["jxl", "psd", "svg"].contains(&e.as_str()) || files::RAW.contains(&e.as_str())
            })
    }

    /// Una foto que se puede "Guardar como": el SVG, que es un dibujo, no.
    pub fn se_exporta(&self) -> bool {
        matches!(self.contenido, Contenido::Foto(_)) && self.archivo.as_ref().is_some_and(|p| files::extension(p) != "svg")
    }

    /// Medidas de la foto tal como se ve, ya girada.
    pub fn medidas_vistas(&self) -> (u32, u32) {
        let (w, h) = self.medidas();
        if (self.postura().0 / 90.0).round() as i32 % 2 != 0 { (h, w) } else { (w, h) }
    }

    /// Giro y volteo con los que se ve lo abierto.
    pub fn postura(&self) -> (f32, bool) {
        let camara = if let Contenido::Foto(f) = &self.contenido { (f.giro, f.espejo) } else { (0.0, false) };
        files::componer(camara, self.giro, self.espejo)
    }

    /// `H` voltea de lado a lado; `V`, de arriba abajo (lo mismo más media vuelta).
    fn voltear(&mut self, vertical: bool) {
        if self.es_audio() {
            return;
        }
        self.espejo = !self.espejo;
        if vertical {
            self.giro = (self.giro + 180.0) % 360.0;
        }
        if self.recortando {
            self.marco_inicial();
        }
    }

    fn alternar_cuentagotas(&mut self) {
        self.cuentagotas = !self.cuentagotas && matches!(self.contenido, Contenido::Foto(_));
        self.color = None;
    }

    /// El color de la foto bajo el ratón.
    fn mirar_color(&mut self, gfx: &gfx::Gfx) {
        self.color = None;
        let (x, y) = self.en_foto();
        let Contenido::Foto(f) = &self.contenido else { return };
        let (giro, espejo) = self.postura();
        if !self.cuentagotas || !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
            return;
        }
        let (u, v) = files::en_original(x, y, giro, espejo);
        let Some((bmp, _)) = f.cuadros.get(self.cuadro) else { return };
        // SAFETY: consulta a un bitmap propio.
        let m = unsafe { bmp.GetPixelSize() };
        let punto = |f: f32, lado: u32| ((f * lado as f32) as u32).min(lado.saturating_sub(1));
        self.color = gfx.leer(bmp, punto(u, m.width), punto(v, m.height), 1, 1).map(|p| [p[2], p[1], p[0]]);
    }

    /// `D`: la foto abierta y, a su lado, la siguiente, con el mismo zoom. Otra vez, se quita.
    fn alternar_comparar(&mut self, gfx: &gfx::Gfx) {
        if self.comparar.take().is_some() || self.es_audio() {
            return;
        }
        (self.zoom, self.despl, self.desde) = (0.0, (0.0, 0.0), None);
        self.comparar_con(gfx, 1);
    }

    /// Cambia la foto de la derecha por la que esté `paso` más allá, saltando la abierta y los videos.
    fn comparar_con(&mut self, gfx: &gfx::Gfx, paso: isize) {
        let Some(abierta) = self.posicion() else { return };
        let total = self.archivos.len() as isize;
        let desde = self.comparar.as_ref().and_then(|c| self.archivos.iter().position(|p| *p == c.0)).unwrap_or(abierta) as isize;
        for i in 1..total {
            let ruta = &self.archivos[(desde + i * paso).rem_euclid(total) as usize];
            if self.posicion() != self.archivos.iter().position(|p| p == ruta)
                && !files::es_video(ruta)
                && !files::es_audio(ruta)
                && let Ok(foto) = media::cargar_ya(gfx, ruta)
            {
                self.comparar = Some((ruta.clone(), foto));
                return;
            }
        }
    }

    pub fn proporcion_elegida(&self) -> Option<(u32, u32)> {
        let (w, h) = self.medidas_vistas();
        match self.proporcion {
            0 => None,
            1 => Some(files::reducida(w, h)),
            2 => Some((1, 1)),
            i => files::PROPORCIONES.get(i - 3).copied(),
        }
    }

    /// La proporción en fracciones de la foto.
    fn forma(&self) -> Option<f32> {
        let (w, h) = self.medidas_vistas();
        let (a, b) = self.proporcion_elegida()?;
        Some(a as f32 / b as f32 * h as f32 / w.max(1) as f32)
    }

    /// Marco a toda la foto, o lo más grande que permita la proporción.
    fn marco_inicial(&mut self) {
        self.seleccion = Some(self.forma().map_or([0.0, 0.0, 1.0, 1.0], files::recorte_centrado));
    }

    fn alternar_recorte(&mut self) {
        self.recortando = !self.recortando && self.puede_recortar();
        (self.seleccion, self.proporcion, self.menu_proporcion) = (None, 0, false);
        if self.recortando {
            (self.zoom, self.despl) = (0.0, (0.0, 0.0));
            self.marco_inicial();
        }
    }

    fn girar(&mut self) {
        if self.es_audio() {
            return;
        }
        // Volteada, sumar giro la movería hacia el otro lado.
        self.giro = (self.giro + if self.espejo { 270.0 } else { 90.0 }) % 360.0;
        if self.recortando {
            self.marco_inicial();
        }
    }

    /// Abre el menú de clic derecho si ahí está la foto o el video.
    fn empezar_renombrar(&mut self) {
        let Some(base) = self.archivo.as_ref().filter(|_| !self.recortando).and_then(|p| p.file_stem()) else { return };
        self.nombre_nuevo = Some(files::Campo::new(&base.to_string_lossy()));
        self.menu = None;
    }

    /// Solo se ofrece si el giro se puede escribir sin perder nada: nunca en formatos que no se guardan.
    pub fn puede_guardar_giro(&self) -> bool {
        (self.giro != 0.0 || self.espejo)
            && self.puede_recortar()
            && self.archivo.as_ref().is_some_and(|p| ["jpg", "jpeg", "png", "bmp"].contains(&files::extension(p).as_str()))
    }

    fn alternar_repetir(&mut self) {
        self.repetir = !self.repetir;
        self.ajustar_video();
    }

    /// Repetición y velocidad del video abierto.
    fn ajustar_video(&mut self) {
        if let Contenido::Video(v) = &self.contenido {
            // SAFETY: órdenes al motor de video.
            unsafe {
                let _ = v.motor.SetLoop(self.repetir);
                let _ = v.motor.SetDefaultPlaybackRate(self.velocidad);
                let _ = v.motor.SetPlaybackRate(self.velocidad);
            }
        }
    }

    fn contestar_bienvenida(&mut self) {
        self.bienvenida = false;
        if let Some(marca) = files::marca("welcomed") {
            files::recordar(&marca, true);
        }
    }

    fn abrir_menu(&mut self, x: i32, y: i32) {
        let m = self.area_media;
        let (fx, fy) = (x as f32, y as f32);
        let sobre = fx >= m.left && fx < m.right && fy >= m.top && fy < m.bottom;
        let libre = !matches!(self.zona_en(fx, fy), Some(z) if !matches!(z, Zona::Menu(_) | Zona::Nada));
        let hay = self.archivo.is_some() && !matches!(self.contenido, Contenido::Nada | Contenido::Cargando);
        self.menu = (sobre && libre && hay && !self.recortando).then_some(POINT { x, y });
    }

    /// El ratón como fracción de la foto dibujada.
    fn en_foto(&self) -> (f32, f32) {
        let v = self.vista;
        let f = |p: f32, a: f32, b: f32| (p - a) / (b - a).max(1.0);
        (f(self.raton.0, v.left, v.right), f(self.raton.1, v.top, v.bottom))
    }

    pub fn miniatura(&mut self, ruta: &Path) -> Option<(ID2D1Bitmap1, u32, u32)> {
        match self.miniaturas.get(ruta) {
            Some(m) => m.clone(),
            None => {
                self.miniaturas.insert(ruta.to_path_buf(), None);
                let _ = self.pedir.send(ruta.to_path_buf());
                None
            }
        }
    }

    pub fn controles_visibles(&self) -> bool {
        // Con el cursor encima de ellos no se esconden.
        self.arrastre.is_some() || self.movido.elapsed().as_secs_f32() < 2.5 || self.zona_en(self.raton.0, self.raton.1).is_some()
    }

    fn explorar(&mut self, dir: Option<PathBuf>) {
        self.explorando = dir;
        self.paneles = true;
        self.desplazamiento = 0;
        self.seguir = self.explorando.is_none();
        self.releer();
        self.anotar();
    }

    fn anotar(&mut self) {
        if let Some(d) = self.carpeta_visible() {
            self.historial.anotar(d);
        }
    }

    /// Atrás (-1) o adelante (1) por las carpetas visitadas.
    fn moverse(&mut self, paso: isize) {
        if let Some(d) = self.historial.mover(paso) {
            let del_archivo = self.archivo.as_ref().and_then(|a| a.parent()) == Some(d.as_path());
            self.explorar((!del_archivo).then_some(d));
        }
    }

    fn releer(&mut self) {
        (self.carpetas, self.archivos) = self.carpeta_visible().map(|d| files::listar(&d, self.orden)).unwrap_or_default();
    }

    fn abrir(&mut self, gfx: &mut gfx::Gfx, ruta: PathBuf) {
        // Soltar primero el video anterior: deja de sonar aunque el nuevo tarde o falle.
        self.contenido = Contenido::Nada;
        (self.zoom, self.giro, self.despl, self.cuadro) = (0.0, 0.0, (0.0, 0.0), 0);
        self.pausada = false;
        (self.espejo, self.cuentagotas, self.color, self.comparar) = (false, false, None, None);
        self.desde = None;
        (self.recortando, self.seleccion, self.menu_proporcion, self.menu) = (false, None, false, None);
        self.nombre_nuevo = None;
        let datos = std::fs::metadata(&ruta).ok();
        self.bytes = datos.as_ref().map(|m| m.len());
        self.fecha = datos.map(|m| fecha(m.last_write_time())).unwrap_or_default();
        self.serie += 1;
        self.toma = None;
        let video = files::es_video(&ruta);
        let audio = files::es_audio(&ruta);
        self.subtitulos = if video || audio { extras::subtitulos_de(&ruta) } else { Vec::new() };
        if video || audio {
            if video && gfx.acelerar() {
                // Las miniaturas eran del dibujo anterior: se vuelven a pedir.
                self.miniaturas.clear();
            }
            let abierto = media::Video::abrir(gfx, self.ventana, &ruta, self.serie, self.volumen, self.silencio).map(Contenido::Video);
            self.contenido = abierto.unwrap_or_else(|_| Contenido::Error(files::nombre(&ruta)));
            self.ajustar_video();
        } else {
            self.contenido = Contenido::Cargando;
        }
        let cambia_carpeta = self.explorando.is_some() || self.archivo.as_ref().and_then(|a| a.parent()) != ruta.parent();
        let titulo = format!("rustyviewer - {}", files::nombre(&ruta));
        self.archivo = Some(ruta);
        self.explorando = None;
        self.seguir = true;
        if cambia_carpeta || self.posicion().is_none() {
            self.releer();
        }
        self.anotar();
        // Con la carpeta ya leída se sabe cuáles son las vecinas.
        self.cargar(gfx);
        // SAFETY: cambiar el título no reentra en el estado (el mensaje lo atiende DefWindowProc).
        unsafe {
            let _ = SetWindowTextW(self.ventana, &HSTRING::from(titulo));
        }
    }

    /// Pide la foto abierta y sus vecinas, y la pone si ya está.
    fn cargar(&mut self, gfx: &mut gfx::Gfx) {
        let es_foto = |p: &Path| !files::es_video(p) && !files::es_audio(p);
        let Some(ruta) = self.archivo.clone().filter(|p| es_foto(p)) else { return };
        let vecinas: Vec<PathBuf> = self
            .posicion()
            .into_iter()
            .flat_map(|i| [1, -1].map(|paso| files::vecino(i, paso, self.archivos.len())))
            .flatten()
            .filter_map(|j| self.archivos.get(j))
            .filter(|p| **p != ruta && es_foto(p))
            .cloned()
            .collect();
        self.cargador.pedir(&ruta, &vecinas);
        self.poner(gfx);
    }

    /// Si la foto que se espera ya está decodificada, pasa a verse.
    fn poner(&mut self, gfx: &mut gfx::Gfx) -> bool {
        if !matches!(self.contenido, Contenido::Cargando) {
            return false;
        }
        let Some(ruta) = self.archivo.clone() else { return false };
        // Mientras se dibuja por software se guardan: al llegar la tarjeta hay que volver a subirlas.
        let Some(d) = self.cargador.tomar(&ruta, gfx.grafica) else { return false };
        let abierto = match &*d {
            media::Decodificada::Fija(f) => media::subir(gfx, f),
            media::Decodificada::Otra => media::foto(gfx, &ruta),
            media::Decodificada::Rota => Err(Error::empty()),
        };
        self.contenido = abierto.map_or_else(|_| Contenido::Error(files::nombre(&ruta)), Contenido::Foto);
        if let Contenido::Foto(f) = &self.contenido
            && f.animada()
        {
            self.toca = Instant::now() + Duration::from_millis(f.cuadros[0].1.into());
            despertar(self.ventana, self.toca, self.serie);
        }
        // El marco de recorte se puso sin saber las medidas.
        if self.recortando {
            self.marco_inicial();
        }
        true
    }

    /// El zoom y desplazamiento que toca dibujar ahora.
    pub fn vista_zoom(&mut self) -> (f32, (f32, f32)) {
        if let Some((z, d, cuando)) = self.desde {
            let t = cuando.elapsed().as_secs_f32();
            if t < files::DURA_ZOOM {
                let ahora = files::deslizar(z, self.zoom, t);
                let u = files::avance(z, self.zoom, ahora, files::deslizar(0.0, 1.0, t));
                return (ahora, (d.0 + (self.despl.0 - d.0) * u, d.1 + (self.despl.1 - d.1) * u));
            }
            self.desde = None;
        }
        (self.zoom, self.despl)
    }

    /// Cambia el zoom deslizándose desde donde se ve ahora.
    fn acercar(&mut self, zoom: f32, despl: (f32, f32)) {
        if self.es_audio() {
            return;
        }
        let (z, d) = self.vista_zoom();
        (self.zoom, self.despl) = (zoom, despl);
        self.desde = Some((z, d, Instant::now()));
    }

    /// Escala de la foto sin zoom y sus medidas tal como se ve.
    pub fn encaje(&self) -> (f32, (f32, f32)) {
        let (w, h) = self.medidas_vistas();
        let m = self.area_media;
        // Un video llena el hueco y el recorte necesita sitio para sus tiradores; una foto pequeña, solo si se pide.
        let estirar = self.recortando || self.ampliar || matches!(self.contenido, Contenido::Video(_));
        let foto = (w.max(1) as f32, h.max(1) as f32);
        (files::encaje(foto, (m.right - m.left, m.bottom - m.top), estirar), foto)
    }

    /// Pone el nivel `zoom` sin mover lo que hay en `ancla` (desde el centro).
    fn zoom_a(&mut self, zoom: f32, ancla: (f32, f32)) {
        let despl = if zoom == 0.0 { (0.0, 0.0) } else { files::anclar(self.despl, ancla, 2f32.powf(zoom - self.zoom)) };
        self.acercar(zoom, despl);
    }

    /// Ctrl+0, Ctrl+1 y Ctrl+F: tamaño real o llenar la ventana; repetido, vuelve a ajustar.
    fn alternar_zoom(&mut self, llenar: bool) {
        let (base, (w, h)) = self.encaje();
        let m = self.area_media;
        let objetivo = if llenar { ((m.right - m.left) / w).max((m.bottom - m.top) / h) } else { 1.0 };
        let nivel = (objetivo / base).log2();
        self.zoom_a(if (self.zoom - nivel).abs() < 0.01 { 0.0 } else { nivel }, (0.0, 0.0));
    }

    fn cambiar_orden(&mut self) {
        self.orden = self.orden.siguiente();
        if let Some(marca) = files::marca("order") {
            // Sin marca, por nombre.
            files::recordar(&marca, self.orden != files::Orden::Nombre);
            if self.orden != files::Orden::Nombre {
                let _ = std::fs::write(marca, if self.orden == files::Orden::Peso { "size" } else { "date" });
            }
        }
        self.seguir = true;
        self.releer();
    }

    fn alternar_ampliar(&mut self) {
        self.ampliar = !self.ampliar;
        if let Some(marca) = files::marca("enlarge") {
            files::recordar(&marca, self.ampliar);
        }
        self.zoom_a(0.0, (0.0, 0.0));
    }

    /// Acerca o aleja `pasos` sin mover lo que hay en `punto` (o en el centro).
    fn zoom_en(&mut self, pasos: f32, punto: Option<(f32, f32)>) {
        // Alejar llega hasta como se abrió, no más; acercar, hasta el 800 %, como Fotos de Windows.
        let tope = (8.0 / self.encaje().0).log2().max(0.0);
        let nuevo = (self.zoom + pasos).clamp(self.zoom.min(0.0), tope);
        let m = self.area_media;
        let ancla = punto.map_or((0.0, 0.0), |(mut x, y)| {
            // Comparando, las dos mitades acercan igual: cuenta el punto dentro de la suya.
            if self.comparar.is_some() && x > m.right {
                x -= m.right - m.left;
            }
            (x - (m.left + m.right) / 2.0, y - (m.top + m.bottom) / 2.0)
        });
        self.zoom_a(nuevo, ancla);
    }

    /// Tras borrar: pasa al siguiente (o al anterior). Si el archivo sigue ahí, lo vuelve a abrir.
    fn tras_eliminar(&mut self, gfx: &mut gfx::Gfx, ruta: PathBuf) {
        if ruta.exists() {
            return self.abrir(gfx, ruta);
        }
        let i = self.posicion();
        self.miniaturas.remove(&ruta);
        self.archivo = None;
        self.releer_de(ruta.parent());
        match i.and_then(|i| self.archivos.get(i.min(self.archivos.len().saturating_sub(1)))) {
            Some(p) if self.explorando.is_none() => self.abrir(gfx, p.clone()),
            _ => self.sin_archivo(&ruta),
        }
    }

    /// Cierra el archivo abierto y deja la lista de su carpeta.
    fn cerrar_archivo(&mut self) {
        let Some(ruta) = self.archivo.take() else { return };
        self.contenido = Contenido::Nada;
        self.sin_archivo(&ruta);
    }

    /// Ya no hay archivo abierto: se queda en la carpeta de `ruta`, el último.
    fn sin_archivo(&mut self, ruta: &Path) {
        // SAFETY: quita el nombre del último archivo del título.
        unsafe {
            let _ = SetWindowTextW(self.ventana, w!("rustyviewer"));
        }
        if self.explorando.is_none() {
            self.explorando = ruta.parent().map(Path::to_path_buf);
        }
        self.releer();
    }

    fn releer_de(&mut self, dir: Option<&Path>) {
        if self.explorando.is_none()
            && let Some(d) = dir
        {
            (self.carpetas, self.archivos) = files::listar(d, self.orden);
        } else {
            self.releer();
        }
    }

    fn saltar(&mut self, gfx: &mut gfx::Gfx, paso: isize) {
        let Some(i) = self.posicion() else { return };
        if let Some(p) = files::vecino(i, paso, self.archivos.len()).and_then(|j| self.archivos.get(j)) {
            self.abrir(gfx, p.clone());
        }
    }

    /// Un video o una animación detenida: lo que se ve se puede guardar como imagen.
    pub fn hay_cuadro(&self) -> bool {
        match &self.contenido {
            Contenido::Video(v) => !v.es_audio(),
            Contenido::Foto(f) => f.animada() && self.pausada,
            _ => false,
        }
    }

    /// `,` y `.`: un cuadro atrás o adelante.
    fn paso(&mut self, gfx: &gfx::Gfx, adelante: bool) {
        match &mut self.contenido {
            Contenido::Video(v) => v.paso(adelante),
            Contenido::Foto(f) if f.animada() => {
                self.pausada = true;
                let n = f.cuadros.len();
                if adelante {
                    f.avanzar(gfx, &mut self.cuadro);
                } else if n > 1 {
                    // shortcut: WebP y AVIF animados se leen cuadro a cuadro y solo van hacia delante.
                    self.cuadro = (self.cuadro + n - 1) % n;
                }
            }
            _ => {}
        }
    }

    fn pausar(&mut self) {
        if matches!(&self.contenido, Contenido::Foto(f) if f.animada()) {
            self.pausada = !self.pausada;
            if !self.pausada {
                // Serie nueva: el aviso que quedara pendiente ya no cuenta.
                self.serie += 1;
                self.toca = Instant::now();
                despertar(self.ventana, self.toca, self.serie);
            }
            return;
        }
        let Contenido::Video(v) = &self.contenido else { return };
        // SAFETY: órdenes al motor de video.
        unsafe {
            if v.reproduciendo() {
                let _ = v.motor.Pause();
            } else {
                if v.motor.IsEnded().as_bool() {
                    let _ = v.motor.SetCurrentTime(0.0);
                }
                let _ = v.motor.Play();
            }
        }
    }

    fn poner_volumen(&mut self, volumen: f64, silencio: bool) {
        self.volumen = volumen.clamp(0.0, 1.0);
        self.silencio = silencio;
        if let Contenido::Video(v) = &self.contenido {
            // SAFETY: órdenes al motor de video.
            unsafe {
                let _ = v.motor.SetVolume(self.volumen);
                let _ = v.motor.SetMuted(silencio);
            }
        }
    }

    fn ir_a(&mut self, segundos: f64) {
        if let Contenido::Video(v) = &self.contenido {
            // SAFETY: órdenes al motor de video.
            unsafe {
                let d = v.motor.GetDuration();
                if d.is_finite() {
                    let _ = v.motor.SetCurrentTime(segundos.clamp(0.0, d));
                }
            }
        }
    }

    fn arrastrar(&mut self) {
        let x = self.raton.0;
        let f = |(a, b): (f32, f32)| ((x - a) / (b - a).max(1.0)).clamp(0.0, 1.0) as f64;
        match self.arrastre {
            Some(Zona::Seleccion(hx, hy)) => {
                let (x, y) = self.en_foto();
                let ((px, py), s) = self.asidero;
                self.seleccion = Some(files::ajustar_recorte(s, (hx, hy), (x - px, y - py), self.forma()));
            }
            Some(Zona::Volumen) => self.poner_volumen(f(self.pista_volumen), false),
            Some(Zona::Tiempo) => {
                if let Contenido::Video(v) = &self.contenido {
                    // SAFETY: consulta al motor.
                    let d = unsafe { v.motor.GetDuration() };
                    self.ir_a(f(self.pista_tiempo) * d);
                }
            }
            _ => {}
        }
    }

    fn zona_en(&self, x: f32, y: f32) -> Option<Zona> {
        self.zonas.iter().rev().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|z| z.1.clone())
    }

    fn pulsar(&mut self, gfx: &mut gfx::Gfx, zona: Zona) -> Option<Accion> {
        // Cualquier clic fuera del menú lo cierra.
        if !matches!(zona, Zona::Proporciones | Zona::Proporcion(_) | Zona::Nada) {
            self.menu_proporcion = false;
        }
        match zona {
            Zona::Lista => self.paneles = !self.paneles,
            Zona::Anterior => self.saltar(gfx, -1),
            Zona::Siguiente => self.saltar(gfx, 1),
            Zona::Atras => self.moverse(-1),
            Zona::Adelante => self.moverse(1),
            Zona::Minimizar => return Some(Accion::Minimizar),
            Zona::Maximizar => return Some(Accion::Maximizar),
            Zona::Cerrar => return Some(Accion::Cerrar),
            Zona::Completa => return Some(Accion::Completa),
            Zona::Alejar => self.zoom_en(-0.25, None),
            Zona::Acercar => self.zoom_en(0.25, None),
            Zona::Ajustar => self.zoom_a(0.0, (0.0, 0.0)),
            Zona::Girar => self.girar(),
            Zona::Comparando => self.alternar_comparar(gfx),
            Zona::CerrarAtajos => self.atajos = false,
            Zona::Recortar => self.alternar_recorte(),
            Zona::Cancelar => self.alternar_recorte(),
            Zona::Proporciones => self.menu_proporcion = !self.menu_proporcion,
            Zona::Proporcion(i) => {
                (self.proporcion, self.menu_proporcion) = (i, false);
                self.marco_inicial();
            }
            Zona::Guardar => return Some(Accion::GuardarRecorte),
            Zona::Seleccion(..) => {
                self.asidero = (self.en_foto(), self.seleccion?);
                self.arrastre = Some(zona);
            }
            Zona::Pausa => self.pausar(),
            Zona::Repetir => self.alternar_repetir(),
            Zona::Velocidad => {
                self.velocidad = files::otra_velocidad(self.velocidad);
                self.ajustar_video();
            }
            Zona::Info => self.info = !self.info,
            Zona::Copiar => return Some(Accion::Copiar),
            Zona::Ubicacion => return Some(Accion::Ubicacion),
            Zona::Silencio => self.poner_volumen(self.volumen, !self.silencio),
            Zona::Volumen | Zona::Tiempo => {
                self.arrastre = Some(zona);
                self.arrastrar();
            }
            Zona::Abrir(p) => self.abrir(gfx, p),
            Zona::Carpeta(d) => self.explorar(d),
            Zona::Menu(opcion) => {
                self.menu = None;
                return match opcion {
                    Opcion::Compartir => Some(Accion::Compartir),
                    Opcion::Copiar => Some(Accion::CopiarArchivo),
                    Opcion::CopiarRuta => Some(Accion::Copiar),
                    Opcion::AbrirCon => Some(Accion::AbrirCon),
                    Opcion::Ubicacion => Some(Accion::Ubicacion),
                    Opcion::Fondo => Some(Accion::Fondo),
                    Opcion::Eliminar => Some(Accion::Eliminar),
                    Opcion::GuardarGiro => Some(Accion::GuardarGiro),
                    Opcion::Presentacion => Some(Accion::Presentar),
                    Opcion::Renombrar => {
                        self.empezar_renombrar();
                        None
                    }
                    Opcion::Predeterminado => Some(Accion::Predeterminado),
                    Opcion::Imprimir => Some(Accion::Imprimir),
                    Opcion::GuardarCuadro => Some(Accion::GuardarCuadro),
                    Opcion::GuardarComo => Some(Accion::GuardarComo),
                    Opcion::Voltear => {
                        self.voltear(false);
                        None
                    }
                    Opcion::Cuentagotas => {
                        self.alternar_cuentagotas();
                        None
                    }
                    Opcion::Comparar => {
                        self.alternar_comparar(gfx);
                        None
                    }
                    Opcion::Atajos => {
                        self.atajos = true;
                        None
                    }
                    Opcion::Orden => {
                        self.cambiar_orden();
                        None
                    }
                    Opcion::Ampliar => {
                        self.alternar_ampliar();
                        None
                    }
                    Opcion::Girar => {
                        self.girar();
                        None
                    }
                    Opcion::Recortar => {
                        self.alternar_recorte();
                        None
                    }
                };
            }
            Zona::Nada => {}
            Zona::AhoraNo => self.contestar_bienvenida(),
            Zona::Elegir => return Some(Accion::Predeterminado),
        }
        None
    }

    fn rueda(&mut self, pasos: f32) {
        let (x, y) = self.raton;
        let sobre = |r: Option<D2D_RECT_F>| r.is_some_and(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom);
        if sobre(self.area_lista) {
            self.desplazamiento = self.desplazamiento.saturating_add_signed(if pasos > 0.0 { -1 } else { 1 });
        } else if sobre(self.area_volumen) || matches!(self.contenido, Contenido::Video(_)) {
            self.poner_volumen(self.volumen + 0.05 * pasos.signum() as f64, false);
        } else {
            let punto = (x >= 0.0).then_some((x, y));
            self.zoom_en(files::PASO_RUEDA * pasos, punto);
        }
    }

    fn tecla(&mut self, gfx: &mut gfx::Gfx, t: VIRTUAL_KEY) -> Option<Accion> {
        let video = match &self.contenido {
            // SAFETY: consulta al motor.
            Contenido::Video(v) => Some(unsafe { v.motor.GetCurrentTime() }),
            _ => None,
        };
        if let Some(c) = &mut self.nombre_nuevo {
            match t {
                VK_RETURN => return Some(Accion::Renombrar),
                VK_ESCAPE => self.nombre_nuevo = None,
                VK_BACK => c.retroceso(),
                VK_DELETE => c.suprimir(),
                VK_LEFT => c.mover(c.cursor.saturating_sub(1)),
                VK_RIGHT => c.mover(c.cursor + 1),
                VK_HOME => c.mover(0),
                VK_END => c.mover(usize::MAX),
                // Las letras llegan por WM_CHAR.
                _ => {}
            }
            return None;
        }
        // En presentación cualquier tecla la para.
        if self.presentando.is_some() {
            return Some(Accion::Presentar);
        }
        // SAFETY: consulta del teclado.
        if unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 {
            // Ctrl+F llena la ventana; con Mayús, tamaño real.
            let mayus = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            match t {
                VK_ADD | VK_OEM_PLUS => self.zoom_en(0.25, None),
                VK_SUBTRACT | VK_OEM_MINUS => self.zoom_en(-0.25, None),
                VK_0 | VK_NUMPAD0 => self.zoom_a(0.0, (0.0, 0.0)),
                VK_1 | VK_NUMPAD1 => self.alternar_zoom(false),
                VK_F => self.alternar_zoom(!mayus),
                _ => {}
            }
            return match t {
                VK_V => Some(Accion::Pegar),
                VK_Z if !self.borrados.is_empty() => Some(Accion::Deshacer),
                VK_P if matches!(self.contenido, Contenido::Foto(_)) => Some(Accion::Imprimir),
                VK_C if self.archivo.is_some() => Some(Accion::CopiarArchivo),
                VK_S if mayus && self.se_exporta() => Some(Accion::GuardarComo),
                VK_S if self.hay_cuadro() => Some(Accion::GuardarCuadro),
                VK_S if self.puede_guardar_giro() => Some(Accion::GuardarGiro),
                _ => None,
            };
        }
        // Cualquier tecla cierra el menú; Esc no hace nada más.
        if self.menu.take().is_some() && t == VK_ESCAPE {
            return None;
        }
        // Con los atajos a la vista, Esc y F1 solo los quitan.
        if t == VK_F1 || (self.atajos && t == VK_ESCAPE) {
            self.atajos = !self.atajos && t == VK_F1;
            return None;
        }
        match t {
            // La tecla de menú, para quien no usa el ratón. shortcut: las opciones se eligen con el ratón.
            VK_APPS => {
                let m = self.area_media;
                self.abrir_menu(((m.left + m.right) / 2.0) as i32, ((m.top + m.bottom) / 2.0) as i32);
            }
            VK_LEFT | VK_RIGHT => {
                let paso: isize = if t == VK_LEFT { -1 } else { 1 };
                if self.comparar.is_some() {
                    self.comparar_con(gfx, paso);
                    return None;
                }
                match video {
                    Some(ahora) => self.ir_a(ahora + 5.0 * paso as f64),
                    None => self.saltar(gfx, paso),
                }
            }
            VK_PRIOR => self.saltar(gfx, -1),
            VK_NEXT => self.saltar(gfx, 1),
            VK_UP => self.poner_volumen(self.volumen + 0.05, false),
            VK_DOWN => self.poner_volumen(self.volumen - 0.05, false),
            VK_SPACE => self.pausar(),
            VK_OEM_COMMA => self.paso(gfx, false),
            VK_OEM_PERIOD => self.paso(gfx, true),
            VK_TAB => self.paneles = !self.paneles,
            VK_M => self.poner_volumen(self.volumen, !self.silencio),
            VK_R => self.girar(),
            VK_F2 => self.empezar_renombrar(),
            VK_F5 if self.archivos.len() > 1 => return Some(Accion::Presentar),
            VK_L => self.alternar_repetir(),
            VK_O => self.cambiar_orden(),
            VK_H => self.voltear(false),
            VK_V => self.voltear(true),
            VK_P => self.alternar_cuentagotas(),
            VK_D => self.alternar_comparar(gfx),
            VK_T => self.con_subtitulos = !self.con_subtitulos,
            VK_ESCAPE if self.cuentagotas => self.alternar_cuentagotas(),
            VK_ESCAPE if self.comparar.is_some() => self.alternar_comparar(gfx),
            VK_C => self.alternar_recorte(),
            VK_RETURN if self.recortando => return Some(Accion::GuardarRecorte),
            VK_ESCAPE if self.menu_proporcion => self.menu_proporcion = false,
            VK_ESCAPE if self.recortando => self.alternar_recorte(),
            VK_F => return Some(Accion::Completa),
            VK_I => self.info = !self.info,
            VK_ADD | VK_OEM_PLUS => self.zoom_en(0.25, None),
            VK_SUBTRACT | VK_OEM_MINUS => self.zoom_en(-0.25, None),
            VK_0 | VK_NUMPAD0 => self.zoom_a(0.0, (0.0, 0.0)),
            VK_DELETE => return Some(Accion::Eliminar),
            VK_ESCAPE if self.completa => return Some(Accion::Completa),
            // Con la lista a la vista solo se cierra el archivo; abierto suelto, el programa.
            VK_ESCAPE if self.paneles => self.cerrar_archivo(),
            VK_ESCAPE => return Some(Accion::Cerrar),
            VK_Q => return Some(Accion::Cerrar),
            _ => {}
        }
        None
    }

    fn mirar_aspecto(&mut self) -> bool {
        let Some(json) = self.ruta_aspecto.as_ref().and_then(|p| std::fs::read_to_string(p).ok()) else { return false };
        if json == self.json_aspecto {
            return false;
        }
        let Some(mut a) = files::Aspecto::de_json(&json) else { return false };
        // La variante "Variable" se ve un 10 % más grande: se usa la normal.
        if a.letra.starts_with("Segoe UI Variable") {
            a.letra = "Segoe UI".into();
        }
        self.aspecto = a;
        self.json_aspecto = json;
        true
    }
}

struct Estado {
    app: App,
    gfx: gfx::Gfx,
}

thread_local!(static ESTADO: RefCell<Option<Estado>> = const { RefCell::new(None) });

/// Ejecuta `f` sobre el estado; `None` si aún no existe o ya se está usando (mensaje reentrante).
fn con_estado<T>(f: impl FnOnce(&mut Estado) -> T) -> Option<T> {
    ESTADO.with(|e| e.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Con video en marcha no hace falta: el siguiente cuadro redibuja todo, y una presentación
/// de más ocupa un turno de pantalla y retrasa los cuadros (se ve como tirones).
fn repintar_interfaz(h: HWND, app: &App) {
    if !matches!(&app.contenido, Contenido::Video(v) if !v.es_audio() && v.reproduciendo()) {
        repintar(h);
    }
}

const WM_ANIMACION: u32 = 0x8003;

/// Avisa a la ventana cuando toca el siguiente cuadro. No se usa `SetTimer`: va a saltos de 15,6 ms
/// y Windows lo atiende el último, así que las animaciones daban tirones.
fn despertar(h: HWND, toca: Instant, serie: isize) {
    let h = h.0 as isize;
    std::thread::spawn(move || {
        // `sleep` de Rust usa el temporizador de alta resolución de Windows.
        std::thread::sleep(toca.saturating_duration_since(Instant::now()));
        // SAFETY: si la ventana ya no existe, solo falla.
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_ANIMACION, WPARAM(serie as usize), LPARAM(0));
        }
    });
}

fn repintar(h: HWND) {
    // SAFETY: marca la ventana para volver a dibujarla.
    unsafe {
        let _ = InvalidateRect(Some(h), None, false);
    }
}

unsafe fn ejecutar(h: HWND, accion: Accion) {
    // SAFETY: órdenes sobre la propia ventana, sin el estado prestado.
    unsafe {
        let archivo = || con_estado(|e| Some((e.app.archivo.clone()?, e.app.textos()))).flatten();
        let avisar = |r: Result<()>, m: &str| {
            if r.is_err() {
                MessageBoxW(Some(h), &HSTRING::from(m), w!("rustyviewer"), MB_OK | MB_ICONWARNING);
            }
        };
        match accion {
            Accion::Compartir => {
                if let Some((ruta, t)) = archivo() {
                    avisar(acciones::compartir(h, &ruta), t.fallo);
                }
            }
            Accion::CopiarArchivo => {
                if let Some((ruta, t)) = archivo() {
                    // El giro con el que se ve la foto; los videos se copian solo como archivo.
                    let giro = con_estado(|e| match &e.app.contenido {
                        Contenido::Foto(_) => Some(e.app.postura()),
                        _ => None,
                    })
                    .flatten();
                    avisar(acciones::copiar_archivo(h, &ruta, giro), t.fallo);
                }
            }
            Accion::AbrirCon => {
                if let Some((ruta, _)) = archivo() {
                    acciones::abrir_con(h, &ruta);
                }
            }
            Accion::Fondo => {
                if let Some((ruta, t)) = archivo() {
                    avisar(acciones::fondo_de_pantalla(&ruta), t.fallo);
                }
            }
            Accion::Predeterminado => {
                let textos = con_estado(|e| {
                    e.app.contestar_bienvenida();
                    e.app.textos()
                });
                repintar(h);
                if let Some(t) = textos {
                    avisar(acciones::predeterminado(h), t.fallo);
                }
            }
            Accion::Minimizar => _ = ShowWindow(h, SW_MINIMIZE),
            // En pantalla completa, el botón de ventana sale de ella y deja la ventana maximizada.
            Accion::Maximizar if con_estado(|e| e.app.completa) == Some(true) => {
                pantalla_completa(h);
                let _ = ShowWindow(h, SW_MAXIMIZE);
            }
            Accion::Maximizar => _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }),
            Accion::Cerrar => _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)),
            Accion::Completa => pantalla_completa(h),
            Accion::Eliminar => eliminar(h),
            Accion::Pegar => {
                if let Some(ruta) = extras::pegar(h) {
                    con_estado(|e| e.app.abrir(&mut e.gfx, ruta));
                    repintar(h);
                }
            }
            Accion::Imprimir => {
                if let Some((ruta, t)) = archivo() {
                    avisar(acciones::imprimir(h, &ruta), t.fallo);
                }
            }
            Accion::Deshacer => {
                let t = con_estado(|e| {
                    let ruta = e.app.borrados.pop()?;
                    if !extras::restaurar(&ruta) {
                        return Some(e.app.textos().fallo);
                    }
                    e.app.abrir(&mut e.gfx, ruta);
                    e.app.releer();
                    None
                })
                .flatten();
                if let Some(t) = t {
                    avisar(Err(Error::empty()), t);
                }
                repintar(h);
            }
            Accion::Renombrar => renombrar(h),
            Accion::GuardarGiro => guardar_giro(h),
            Accion::Presentar => presentar(h),
            Accion::GuardarRecorte => guardar_recorte(h),
            Accion::GuardarCuadro => guardar_cuadro(h),
            Accion::GuardarComo => guardar_como(h),
            Accion::CopiarColor => {
                if let Some([r, g, b]) = con_estado(|e| {
                    e.app.cuentagotas = false;
                    e.app.color.take()
                })
                .flatten()
                {
                    copiar(h, Path::new(&format!("#{r:02X}{g:02X}{b:02X}")));
                }
                repintar(h);
            }
            Accion::Copiar | Accion::Ubicacion => {
                let Some(ruta) = con_estado(|e| e.app.archivo.clone()).flatten() else { return };
                if matches!(accion, Accion::Copiar) { copiar(h, &ruta) } else { mostrar(&ruta) }
            }
        }
    }
}

/// Pregunta dónde guardar la selección, la guarda y la abre.
unsafe fn renombrar(h: HWND) {
    let error = con_estado(|e| {
        let (de, campo) = (e.app.archivo.clone()?, e.app.nombre_nuevo.take()?);
        let t = e.app.textos();
        let Some(a) = files::renombrado(&de, &campo.texto()) else { return Some(t.no_renombra) };
        if a == de {
            return None;
        }
        // Un video abierto tiene el archivo cogido: se suelta antes.
        e.app.contenido = Contenido::Nada;
        let hecho = files::renombrar(&de, &a);
        e.app.miniaturas.remove(&de);
        e.app.releer_de(de.parent());
        e.app.abrir(&mut e.gfx, if hecho.is_ok() { a } else { de });
        e.app.releer();
        hecho.err().map(|_| t.no_renombra)
    })
    .flatten();
    if let Some(m) = error {
        // SAFETY: cuadro de diálogo de la propia ventana, sin el estado prestado.
        unsafe { MessageBoxW(Some(h), &HSTRING::from(m), w!("rustyviewer"), MB_OK | MB_ICONWARNING) };
    }
    repintar(h);
}

unsafe fn guardar_giro(h: HWND) {
    let Some((ruta, (total, espejo), t)) = con_estado(|e| {
        let a = &e.app;
        let Contenido::Foto(f) = &a.contenido else { return None };
        let _ = f;
        a.puede_guardar_giro().then(|| Some((a.archivo.clone()?, a.postura(), a.textos())))?
    })
    .flatten() else {
        return;
    };
    // JPG: se apunta el giro, sin recomprimir. PNG y BMP no guardan orientación: se reescriben, sin pérdida.
    let hecho = if matches!(files::extension(&ruta).as_str(), "jpg" | "jpeg") {
        acciones::guardar_orientacion(&ruta, files::orientacion(total, espejo)).is_ok()
    } else {
        media::guardar_recorte(&ruta, &ruta, total, espejo, [0.0, 0.0, 1.0, 1.0]).is_ok()
    };
    if hecho {
        con_estado(|e| {
            e.app.miniaturas.remove(&ruta);
            e.app.abrir(&mut e.gfx, ruta);
            e.app.releer();
        });
    } else {
        // SAFETY: cuadro de diálogo de la propia ventana, sin el estado prestado.
        unsafe { MessageBoxW(Some(h), &HSTRING::from(t.no_guarda), w!("rustyviewer"), MB_OK | MB_ICONWARNING) };
    }
    repintar(h);
}

/// Empieza o para la presentación.
unsafe fn presentar(h: HWND) {
    let Some((parar, completar)) = con_estado(|e| match e.app.presentando {
        Some(entro) => (true, entro && e.app.completa),
        None => {
            e.app.menu = None;
            e.app.presentando = Some(!e.app.completa);
            (false, !e.app.completa)
        }
    }) else {
        return;
    };
    // SAFETY: temporizador y orden sobre la propia ventana, sin el estado prestado.
    unsafe {
        if completar {
            pantalla_completa(h);
        }
        if parar {
            let _ = KillTimer(Some(h), PASE);
        } else {
            SetTimer(Some(h), PASE, 4000, None);
        }
    }
    con_estado(|e| {
        if parar {
            e.app.presentando = None;
        } else {
            // Los controles no tapan la primera foto.
            e.app.movido = Instant::now().checked_sub(Duration::from_secs(5)).unwrap_or(e.app.movido);
        }
    });
    repintar(h);
}

unsafe fn guardar_recorte(h: HWND) {
    let Some((origen, zona, (giro, espejo), t)) = con_estado(|e| {
        let a = &e.app;
        Some((a.archivo.clone()?, a.seleccion.filter(|_| a.recortando)?, a.postura(), a.textos()))
    })
    .flatten() else {
        return;
    };
    // SAFETY: diálogo de la propia ventana, sin el estado prestado (atiende mensajes).
    let Some(destino) = (unsafe { preguntar_destino(h, &files::destino_recorte(&origen, t.recorte)) }) else { return };
    let error = con_estado(|e| match media::guardar_recorte(&origen, &destino, giro, espejo, zona) {
        Ok(()) => {
            e.app.miniaturas.remove(&destino);
            e.app.abrir(&mut e.gfx, destino);
            e.app.releer();
            None
        }
        Err(_) => Some(t.no_guarda),
    })
    .flatten();
    if let Some(m) = error {
        // SAFETY: cuadro de diálogo de la propia ventana, sin el estado prestado.
        unsafe { MessageBoxW(Some(h), &HSTRING::from(m), w!("rustyviewer"), MB_OK | MB_ICONWARNING) };
    }
    repintar(h);
}

unsafe fn guardar_como(h: HWND) {
    let Some((origen, vista, fotos, t)) = con_estado(|e| {
        let a = &e.app;
        let fotos: Vec<PathBuf> = a.archivos.iter().filter(|p| !files::es_video(p) && !files::es_audio(p) && files::extension(p) != "svg").cloned().collect();
        Some((a.archivo.clone()?, a.postura(), fotos, a.textos()))
    })
    .flatten() else {
        return;
    };
    // SAFETY: diálogo y aviso de la propia ventana, sin el estado prestado.
    unsafe {
        let Some(e) = exportar::preguntar(h, &origen, t.tamano_nuevo, t.toda_carpeta) else { return };
        if e.carpeta {
            if let Some(carpeta) = e.destino.parent() {
                exportar::lote(h, fotos, carpeta.to_path_buf(), files::extension(&e.destino), e.tamano);
            }
            return;
        }
        if media::convertir(&origen, &e.destino, Some(vista), e.tamano).is_err() {
            MessageBoxW(Some(h), &HSTRING::from(t.fallo), w!("rustyviewer"), MB_OK | MB_ICONWARNING);
        }
    }
    con_estado(|e| {
        e.app.miniaturas.clear();
        e.app.releer();
    });
    repintar(h);
}

/// El cuadro que se ve de un video o una animación, como imagen.
unsafe fn guardar_cuadro(h: HWND) {
    let Some((ruta, ancho, alto, bgra, t)) = con_estado(|e| {
        let a = &mut e.app;
        let bmp = match &mut a.contenido {
            Contenido::Video(v) => v.cuadro(&e.gfx),
            Contenido::Foto(f) => f.cuadros.get(a.cuadro).map(|c| c.0.clone()),
            _ => None,
        }?;
        // SAFETY: consulta a un bitmap propio.
        let medidas = unsafe { bmp.GetPixelSize() };
        let mut bgra = e.gfx.leer(&bmp, 0, 0, medidas.width, medidas.height)?;
        // Lo transparente se guarda como se ve.
        bgra.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        Some((a.archivo.clone()?, medidas.width, medidas.height, bgra, a.textos()))
    })
    .flatten() else {
        return;
    };
    let propuesto = files::destino_recorte(&ruta.with_extension("png"), t.cuadro);
    // SAFETY: diálogo y aviso de la propia ventana, sin el estado prestado.
    unsafe {
        let Some(destino) = preguntar_destino(h, &propuesto) else { return };
        if media::guardar_pixeles(&destino, ancho, alto, &bgra).is_err() {
            MessageBoxW(Some(h), &HSTRING::from(t.fallo), w!("rustyviewer"), MB_OK | MB_ICONWARNING);
        }
    }
    con_estado(|e| e.app.releer());
    repintar(h);
}

/// El "Guardar como" de Windows, empezando en la carpeta y con el nombre de `propuesto`.
/// `None` si se cancela.
unsafe fn preguntar_destino(h: HWND, propuesto: &Path) -> Option<PathBuf> {
    let tipos = [
        COMDLG_FILTERSPEC { pszName: w!("PNG"), pszSpec: w!("*.png") },
        COMDLG_FILTERSPEC { pszName: w!("JPEG"), pszSpec: w!("*.jpg;*.jpeg") },
        COMDLG_FILTERSPEC { pszName: w!("BMP"), pszSpec: w!("*.bmp") },
        COMDLG_FILTERSPEC { pszName: w!("TIFF"), pszSpec: w!("*.tif;*.tiff") },
    ];
    let ext = files::extension(propuesto);
    let indice = match ext.as_str() {
        "jpg" | "jpeg" => 2,
        "bmp" => 3,
        "tif" | "tiff" => 4,
        _ => 1,
    };
    // SAFETY: objetos COM locales; la ruta devuelta se libera tras copiarla.
    let elegido = unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        // Sin ninguna personalización, en algunas versiones de Windows este diálogo no llega a salir:
        // un grupo vacío, que no se ve, lo evita.
        let extras: IFileDialogCustomize = d.cast().ok()?;
        extras.StartVisualGroup(1, w!("")).ok()?;
        extras.EndVisualGroup().ok()?;
        d.SetFileTypes(&tipos).ok()?;
        d.SetFileTypeIndex(indice).ok()?;
        d.SetDefaultExtension(&HSTRING::from(ext.as_str())).ok()?;
        d.SetFileName(&HSTRING::from(files::nombre(propuesto))).ok()?;
        if let Some(carpeta) = propuesto.parent()
            && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(carpeta), None)
        {
            let _ = d.SetFolder(&item);
        }
        d.Show(Some(h)).ok()?;
        let ruta = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let elegido = ruta.to_string();
        CoTaskMemFree(Some(ruta.0 as *const _));
        PathBuf::from(elegido.ok()?)
    };
    // Con otra extensión quedaría un PNG disfrazado.
    if ["png", "jpg", "jpeg", "bmp", "tif", "tiff"].contains(&files::extension(&elegido).as_str()) {
        return Some(elegido);
    }
    let mut con_png = elegido.into_os_string();
    con_png.push(".png");
    Some(con_png.into())
}

/// Manda el archivo abierto a la Papelera. Los avisos de Windows atienden mensajes,
/// así que aquí no se puede tener el estado prestado mientras se muestran.
unsafe fn eliminar(h: HWND) {
    // Lo que aún no se ha visto no se borra.
    let Some(ruta) = con_estado(|e| e.app.archivo.clone().filter(|p| p.is_file() && !matches!(e.app.contenido, Contenido::Cargando))).flatten() else {
        return;
    };
    // Un video abierto tiene el archivo cogido: se suelta antes de moverlo.
    con_estado(|e| (e.app.contenido, e.app.recortando) = (Contenido::Nada, false));
    let desde: Vec<u16> = ruta.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut orden = SHFILEOPSTRUCTW {
        hwnd: h,
        wFunc: FO_DELETE,
        pFrom: PCWSTR(desde.as_ptr()),
        // WANTNUKEWARNING: avisa si no puede ir a la Papelera y se borraría del todo.
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_WANTNUKEWARNING.0) as u16,
        ..Default::default()
    };
    // SAFETY: la lista de rutas termina en doble nulo y vive durante la llamada.
    unsafe {
        SHFileOperationW(&mut orden);
    }
    con_estado(|e| {
        if !ruta.exists() {
            e.app.borrados.push(ruta.clone());
        }
        e.app.tras_eliminar(&mut e.gfx, ruta);
    });
    repintar(h);
}

/// La ruta del archivo, al portapapeles.
unsafe fn copiar(h: HWND, ruta: &Path) {
    let texto: Vec<u16> = ruta.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: bloque del tamaño del texto; si el portapapeles lo acepta, pasa a ser suyo.
    unsafe {
        if OpenClipboard(Some(h)).is_err() {
            return;
        }
        if EmptyClipboard().is_ok()
            && let Ok(bloque) = GlobalAlloc(GMEM_MOVEABLE, texto.len() * 2)
        {
            let p = GlobalLock(bloque).cast::<u16>();
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(texto.as_ptr(), p, texto.len());
                let _ = GlobalUnlock(bloque);
                const CF_UNICODETEXT: u32 = 13;
                let _ = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(bloque.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

/// Abre el Explorador con el archivo seleccionado.
unsafe fn mostrar(ruta: &Path) {
    // SAFETY: identificador creado a partir de la ruta y liberado aquí.
    unsafe {
        let id = ILCreateFromPathW(&HSTRING::from(ruta.as_os_str()));
        if !id.is_null() {
            let _ = SHOpenFolderAndSelectItems(id, None, 0);
            ILFree(Some(id));
        }
    }
}

fn fecha(momento: u64) -> String {
    let f = FILETIME { dwLowDateTime: momento as u32, dwHighDateTime: (momento >> 32) as u32 };
    let mut texto = [0u16; 128];
    let mut formato = FDTF_SHORTDATE | FDTF_SHORTTIME;
    // SAFETY: búfer local; la función devuelve cuántos caracteres escribió, con el nulo.
    let n = unsafe { SHFormatDateTimeW(&f, Some(&mut formato), &mut texto) };
    // Windows intercala marcas de dirección invisibles que se dibujan como cuadros.
    String::from_utf16_lossy(&texto[..(n.max(1) - 1) as usize]).replace(['\u{200E}', '\u{200F}'], "")
}

/// Esquinas redondeadas y filo de Windows 11: en pantalla completa se verían como un borde.
unsafe fn marco_de_windows(h: HWND, visible: bool) {
    let esquinas = if visible { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
    let filo: u32 = if visible { DWMWA_COLOR_DEFAULT } else { DWMWA_COLOR_NONE };
    // SAFETY: atributos de la propia ventana, con su tamaño.
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const esquinas).cast(), size_of_val(&esquinas) as u32);
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, (&raw const filo).cast(), size_of_val(&filo) as u32);
    }
}

unsafe fn pantalla_completa(h: HWND) {
    let Some((entrar, mut guardada)) = con_estado(|e| {
        e.app.completa = !e.app.completa;
        e.app.movido = Instant::now();
        (e.app.completa, e.app.posicion_guardada)
    }) else {
        return;
    };
    // La pantalla completa de una presentación no se recuerda.
    let pasando = con_estado(|e| e.app.presentando.is_some()) == Some(true);
    if let Some(marca) = files::marca("fullscreen").filter(|_| !pasando) {
        files::recordar(&marca, entrar);
    }
    // SAFETY: cambia estilo y posición de la propia ventana, sin el estado prestado.
    unsafe {
        let estilo = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        marco_de_windows(h, !entrar);
        if entrar {
            guardada.length = size_of::<WINDOWPLACEMENT>() as u32;
            let _ = GetWindowPlacement(h, &mut guardada);
            con_estado(|e| e.app.posicion_guardada = guardada);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info);
            SetWindowLongPtrW(h, GWL_STYLE, (estilo & !WS_OVERLAPPEDWINDOW.0) as isize);
            let m = info.rcMonitor;
            let _ = SetWindowPos(h, Some(HWND_TOP), m.left, m.top, m.right - m.left, m.bottom - m.top, SWP_FRAMECHANGED);
        } else {
            SetWindowLongPtrW(h, GWL_STYLE, (estilo | WS_OVERLAPPEDWINDOW.0) as isize);
            let _ = SetWindowPlacement(h, &guardada);
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
        }
    }
    repintar(h);
}

fn punto(l: LPARAM) -> (i32, i32) {
    ((l.0 & 0xFFFF) as i16 as i32, ((l.0 >> 16) & 0xFFFF) as i16 as i32)
}

/// Bordes para redimensionar y zona de arrastre de la barra superior (no hay barra de Windows).
unsafe fn zona_no_cliente(h: HWND, l: LPARAM) -> u32 {
    // SAFETY: consultas sobre la propia ventana.
    unsafe {
        let (x, y) = punto(l);
        let mut p = POINT { x, y };
        let _ = ScreenToClient(h, &mut p);
        let mut r = RECT::default();
        let _ = GetClientRect(h, &mut r);
        let maximizada = IsZoomed(h).as_bool();
        con_estado(|e| {
            let a = &e.app;
            if a.completa {
                return HTCLIENT;
            }
            let b = (6.0 * a.escala) as i32;
            if !maximizada {
                let (izq, der, arr, aba) = (p.x < b, p.x >= r.right - b, p.y < b, p.y >= r.bottom - b);
                let borde = match (izq, der, arr, aba) {
                    (true, _, true, _) => Some(HTTOPLEFT),
                    (_, true, true, _) => Some(HTTOPRIGHT),
                    (true, _, _, true) => Some(HTBOTTOMLEFT),
                    (_, true, _, true) => Some(HTBOTTOMRIGHT),
                    (true, ..) => Some(HTLEFT),
                    (_, true, ..) => Some(HTRIGHT),
                    (_, _, true, _) => Some(HTTOP),
                    (.., true) => Some(HTBOTTOM),
                    _ => None,
                };
                if let Some(b) = borde {
                    return b;
                }
            }
            if (p.y as f32) < a.cabeza && a.zona_en(p.x as f32, p.y as f32).is_none() { HTCAPTION } else { HTCLIENT }
        })
        .unwrap_or(HTCLIENT)
    }
}

unsafe extern "system" fn ventana(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: tratamiento estándar de mensajes de la propia ventana.
    unsafe {
        match msg {
            WM_NCCALCSIZE if w.0 != 0 => {
                // El área cliente ocupa toda la ventana; maximizada, Windows la saca un marco por fuera.
                // En pantalla completa sigue constando como maximizada, pero ya no tiene marco que descontar.
                if IsZoomed(h).as_bool() && GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 {
                    let dpi = GetDpiForWindow(h);
                    let marco = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
                    let r = &mut p.rgrc[0];
                    (r.left, r.top, r.right, r.bottom) = (r.left + marco, r.top + marco, r.right - marco, r.bottom - marco);
                }
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                // Más pequeña, los botones se amontonan y el menú no cabe.
                let e = GetDpiForWindow(h) as f32 / 96.0 * ZOOM;
                let tope = &mut (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize;
                tope.x = ((640.0 * e) as i32).min(GetSystemMetrics(SM_CXMAXIMIZED));
                tope.y = ((560.0 * e) as i32).min(GetSystemMetrics(SM_CYMAXIMIZED));
                return LRESULT(0);
            }
            // Alt sola abre un menú que esta ventana no tiene y deja paradas las animaciones y el video.
            WM_SYSCOMMAND if w.0 & 0xFFF0 == SC_KEYMENU as usize && l.0 == 0 => return LRESULT(0),
            WM_NCHITTEST => return LRESULT(zona_no_cliente(h, l) as isize),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(h, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                if r.right > 0 && r.bottom > 0 {
                    con_estado(|e| {
                        e.app.maximizada = IsZoomed(h).as_bool();
                        ui::dibujar(&mut e.gfx, &mut e.app, r.right as f32, r.bottom as f32);
                    });
                }
                let _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            WM_SIZE => {
                if w.0 != SIZE_MINIMIZED as usize {
                    con_estado(|e| e.gfx.redimensionar());
                    repintar(h);
                }
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                con_estado(|e| e.app.escala = (w.0 & 0xFFFF) as f32 / 96.0 * ZOOM);
                let r = *(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let (x, y) = punto(l);
                let mut aviso = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut aviso);
                con_estado(|e| {
                    let a = &mut e.app;
                    let (x, y) = (x as f32, y as f32);
                    if (x, y) == a.raton {
                        return;
                    }
                    if let Some((px, py)) = a.agarre {
                        // Al arrastrar, la foto sigue al ratón sin deslizarse.
                        a.desde = None;
                        a.despl = (a.despl.0 + x - px, a.despl.1 + y - py);
                        a.agarre = Some((x, y));
                    }
                    a.raton = (x, y);
                    a.movido = Instant::now();
                    a.arrastrar();
                    a.mirar_color(&e.gfx);
                    repintar_interfaz(h, a);
                });
                return LRESULT(0);
            }
            WM_MOUSELEAVE | WM_NCMOUSEMOVE => {
                con_estado(|e| {
                    if e.app.raton != (-1.0, -1.0) {
                        (e.app.raton, e.app.color) = ((-1.0, -1.0), None);
                        repintar_interfaz(h, &e.app);
                    }
                });
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (x, y) = punto(l);
                SetCapture(h);
                let accion = con_estado(|e| {
                    let (x, y) = (x as f32, y as f32);
                    e.app.raton = (x, y);
                    if e.app.presentando.is_some() {
                        return Some(Accion::Presentar);
                    }
                    // Un clic fuera de la tarjeta de renombrar la cierra.
                    if e.app.nombre_nuevo.is_some() {
                        if !matches!(e.app.zona_en(x, y), Some(Zona::Nada)) {
                            e.app.nombre_nuevo = None;
                        }
                        return None;
                    }
                    // Con el menú abierto, un clic fuera solo lo cierra.
                    if e.app.menu.is_some() && !matches!(e.app.zona_en(x, y), Some(Zona::Menu(_) | Zona::Nada)) {
                        e.app.menu = None;
                        return None;
                    }
                    if let Some(z) = e.app.zona_en(x, y) {
                        return e.app.pulsar(&mut e.gfx, z);
                    }
                    if e.app.cuentagotas {
                        e.app.mirar_color(&e.gfx);
                        return e.app.color.map(|_| Accion::CopiarColor);
                    }
                    let m = e.app.area_media;
                    let derecha = m.right + if e.app.comparar.is_some() { m.right - m.left } else { 0.0 };
                    if x >= m.left && x < derecha && y >= m.top && y < m.bottom {
                        e.app.menu_proporcion = false;
                        if msg == WM_LBUTTONDBLCLK && !e.app.recortando {
                            return Some(Accion::Completa);
                        }
                        if e.app.zoom > 0.0 {
                            e.app.agarre = Some((x, y));
                        }
                    }
                    None
                })
                .flatten();
                repintar(h);
                if let Some(a) = accion {
                    let _ = ReleaseCapture();
                    ejecutar(h, a);
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                con_estado(|e| (e.app.arrastre, e.app.agarre) = (None, None));
                // La cuadrícula y las medidas solo se ven mientras se arrastra.
                repintar(h);
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                let (x, y) = punto(l);
                con_estado(|e| e.app.abrir_menu(x, y));
                repintar(h);
                return LRESULT(0);
            }
            // Pulsar la barra de título o cambiar de ventana cierra el menú.
            WM_NCLBUTTONDOWN | WM_KILLFOCUS => {
                if con_estado(|e| e.app.menu.take()).flatten().is_some() {
                    repintar(h);
                }
            }
            WM_MOUSEWHEEL => {
                con_estado(|e| e.app.menu = None);
                let pasos = ((w.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
                con_estado(|e| e.app.rueda(pasos));
                repintar(h);
                return LRESULT(0);
            }
            // Sin preguntar al eliminar, dejar Supr pulsada no debe llevarse la carpeta entera.
            WM_KEYDOWN if w.0 == VK_DELETE.0 as usize && l.0 & (1 << 30) != 0 => return LRESULT(0),
            WM_KEYDOWN => {
                let accion = con_estado(|e| e.app.tecla(&mut e.gfx, VIRTUAL_KEY(w.0 as u16))).flatten();
                repintar(h);
                if let Some(a) = accion {
                    ejecutar(h, a);
                }
                return LRESULT(0);
            }
            WM_DROPFILES => {
                let soltado = HDROP(w.0 as *mut _);
                let mut nombre = vec![0u16; 32768];
                let n = DragQueryFileW(soltado, 0, Some(&mut nombre)) as usize;
                DragFinish(soltado);
                if n > 0 {
                    let ruta = PathBuf::from(String::from_utf16_lossy(&nombre[..n]));
                    con_estado(|e| if ruta.is_dir() { e.app.explorar(Some(ruta)) } else { e.app.abrir(&mut e.gfx, ruta) });
                    repintar(h);
                }
                return LRESULT(0);
            }
            WM_TIMER if w.0 == PASE => {
                con_estado(|e| {
                    // Un video se ve entero antes de pasar, y una foto no pasa sin haberse visto.
                    if !matches!(&e.app.contenido, Contenido::Video(v) if v.reproduciendo()) && !matches!(e.app.contenido, Contenido::Cargando) {
                        e.app.saltar(&mut e.gfx, 1);
                    }
                });
                repintar(h);
                return LRESULT(0);
            }
            WM_CHAR => {
                con_estado(|e| {
                    if let (Some(c), Some(letra)) = (&mut e.app.nombre_nuevo, char::from_u32(w.0 as u32)) {
                        c.escribir(letra);
                    }
                });
                repintar(h);
                return LRESULT(0);
            }
            WM_TIMER => {
                con_estado(|e| {
                    let quieto = e.app.completa && !e.app.controles_visibles();
                    // Con el ratón parado sobre un icono sale su nombre.
                    let parado = (0.4..1.0).contains(&e.app.movido.elapsed().as_secs_f32());
                    let sonando = matches!(&e.app.contenido, Contenido::Video(v) if v.es_audio() && v.reproduciendo());
                    if e.app.mirar_aspecto() || quieto || parado || sonando {
                        repintar(h);
                    }
                    // Con el ratón quieto no llega WM_SETCURSOR: el cursor se oculta desde aquí.
                    let mut p = POINT::default();
                    if quieto && e.app.menu.is_none() && GetCursorPos(&mut p).is_ok() && WindowFromPoint(p) == h {
                        SetCursor(None);
                    }
                });
                return LRESULT(0);
            }
            WM_ANIMACION => {
                con_estado(|e| {
                    // El aviso de una animación que ya se cerró se ignora.
                    if w.0 as isize != e.app.serie || e.app.pausada {
                        return;
                    }
                    let Contenido::Foto(f) = &mut e.app.contenido else { return };
                    let Some(ms) = f.avanzar(&e.gfx, &mut e.app.cuadro) else { return };
                    // Descuenta lo que tardan el aviso y la decodificación.
                    e.app.toca = (e.app.toca + Duration::from_millis(ms.into())).max(Instant::now());
                    despertar(h, e.app.toca, e.app.serie);
                    repintar(h);
                });
                return LRESULT(0);
            }
            media::WM_VIDEO => {
                con_estado(|e| {
                    let Contenido::Video(v) = &e.app.contenido else { return };
                    if v.serie != l.0 {
                        return;
                    }
                    if w.0 as i32 == MF_MEDIA_ENGINE_EVENT_ERROR.0 {
                        let nombre = e.app.archivo.as_deref().map(files::nombre).unwrap_or_default();
                        e.app.contenido = Contenido::Error(nombre);
                    }
                    repintar_interfaz(h, &e.app);
                });
                return LRESULT(0);
            }
            exportar::WM_LOTE => {
                let titulo = con_estado(|e| {
                    e.app.miniaturas.clear();
                    e.app.releer();
                    (e.app.textos(), e.app.archivo.as_deref().map(files::nombre))
                });
                if let Some((t, nombre)) = titulo {
                    let titulo = nombre.map_or_else(|| "rustyviewer".into(), |n| format!("rustyviewer - {n}"));
                    let _ = SetWindowTextW(h, &HSTRING::from(titulo));
                    repintar(h);
                    let aviso = format!("{}: {}\n{}: {}", t.convertidas, w.0, t.fallidas, l.0);
                    MessageBoxW(Some(h), &HSTRING::from(aviso), w!("rustyviewer"), MB_OK | MB_ICONINFORMATION);
                }
                return LRESULT(0);
            }
            carga::WM_CARGADA => {
                let puesta = con_estado(|e| {
                    let puesta = e.app.poner(&mut e.gfx);
                    // Lo que llegó era otra cosa: si la que falta no está en camino, se vuelve a pedir.
                    if !puesta && matches!(e.app.contenido, Contenido::Cargando) {
                        e.app.cargar(&mut e.gfx);
                    }
                    puesta
                });
                if puesta == Some(true) {
                    repintar(h);
                }
                return LRESULT(0);
            }
            gfx::WM_GRAFICA => {
                con_estado(|e| {
                    if !e.gfx.acelerar() {
                        return;
                    }
                    // Lo subido era del dibujo anterior.
                    e.app.miniaturas.clear();
                    if let Contenido::Video(v) = &mut e.app.contenido {
                        v.soltar_grafica();
                    }
                    if matches!(e.app.contenido, Contenido::Foto(_)) {
                        e.app.serie += 1;
                        e.app.cuadro = 0;
                        e.app.contenido = Contenido::Cargando;
                        e.app.cargar(&mut e.gfx);
                    }
                });
                repintar(h);
                return LRESULT(0);
            }
            media::WM_MINIATURA => {
                con_estado(|e| {
                    while let Ok((ruta, ancho, alto, bgra)) = e.app.hechas.try_recv() {
                        if let Ok(b) = e.gfx.bitmap(ancho, alto, &bgra) {
                            e.app.miniaturas.insert(ruta, Some((b, ancho, alto)));
                        }
                    }
                });
                repintar(h);
                return LRESULT(0);
            }
            WM_SETCURSOR if (l.0 & 0xFFFF) as u32 == HTCLIENT => {
                let flecha = con_estado(|e| {
                    let (x, y) = e.app.raton;
                    match e.app.arrastre.clone().or_else(|| e.app.zona_en(x, y))? {
                        Zona::Seleccion(0, 0) => Some(IDC_SIZEALL),
                        Zona::Seleccion(_, 0) => Some(IDC_SIZEWE),
                        Zona::Seleccion(0, _) => Some(IDC_SIZENS),
                        Zona::Seleccion(hx, hy) => Some(if hx == hy { IDC_SIZENWSE } else { IDC_SIZENESW }),
                        _ => None,
                    }
                })
                .flatten();
                if let Some(flecha) = flecha {
                    SetCursor(LoadCursorW(None, flecha).ok());
                    return LRESULT(1);
                }
                if con_estado(|e| e.app.completa && e.app.menu.is_none() && !e.app.controles_visibles()) == Some(true) {
                    SetCursor(None);
                    return LRESULT(1);
                }
            }
            WM_DESTROY => {
                // El volumen se recuerda para la próxima vez.
                if let (Some(marca), Some((v, m))) = (files::marca("volume"), con_estado(|e| (e.app.volumen, e.app.silencio))) {
                    let _ = marca.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::write(marca, format!("{v} {}", u8::from(m)));
                }
                // Suelta el video antes de salir para que no siga sonando.
                ESTADO.with(|e| e.borrow_mut().take());
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, msg, w, l)
    }
}

/// Mientras hay video en marcha se sigue el refresco de la pantalla; si no, se duerme.
unsafe fn bucle(h: HWND) {
    let mut msg = MSG::default();
    // SAFETY: bucle de mensajes estándar.
    unsafe {
        loop {
            let en_marcha = con_estado(|e| match &mut e.app.contenido {
                Contenido::Video(v) if !v.es_audio() && v.reproduciendo() => {
                    true
                }
                _ => e.app.desde.is_some(),
            }) == Some(true);
            if en_marcha && !IsIconic(h).as_bool() {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        return;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                // Un temporizador de pocos ms dura en realidad hasta 16: los cuadros llegaban a destiempo.
                con_estado(|e| e.gfx.esperar_refresco());
                let nuevo = con_estado(|e| match &mut e.app.contenido {
                    Contenido::Video(v) if !v.es_audio() && v.reproduciendo() => v.hay_cuadro_nuevo() || e.app.desde.is_some(),
                    _ => e.app.desde.is_some(),
                });
                if nuevo == Some(true) {
                    repintar(h);
                    // Dibuja ya, sin esperar a que la cola de mensajes quede vacía.
                    let _ = UpdateWindow(h);
                }
            } else {
                if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

fn main() -> Result<()> {
    if std::env::args_os().skip(1).any(|a| a == "--uninstall") {
        acciones::desinstalar();
        return Ok(());
    }
    let archivo = files::archivo_de(std::env::args_os().skip(1)).and_then(|a| std::path::absolute(a).ok());
    // SAFETY: arranque estándar de una ventana Win32.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let modulo: HINSTANCE = GetModuleHandleW(None)?.into();
        let clase = w!("rustyviewer");
        RegisterClassW(&WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(ventana),
            hInstance: modulo,
            // El recurso 1 es el icono que enlaza build.rs.
            hIcon: LoadIconW(Some(modulo), PCWSTR(1 as *const u16)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: clase,
            ..Default::default()
        });
        let h = CreateWindowExW(Default::default(), clase, w!("rustyviewer"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 1360, 820, None, None, Some(modulo), None)?;
        marco_de_windows(h, true);
        DragAcceptFiles(h, true);

        let (pedir, hechas) = media::hilo_miniaturas(h);
        let recordado = files::marca("volume").and_then(|m| std::fs::read_to_string(m).ok()).and_then(|s| files::leer_volumen(&s)).unwrap_or((1.0, false));
        let mut app = App {
            ventana: h,
            archivo: None,
            bytes: None,
            contenido: Contenido::Nada,
            explorando: None,
            historial: Default::default(),
            carpetas: Vec::new(),
            archivos: Vec::new(),
            desplazamiento: 0,
            seguir: false,
            paneles: false,
            info: false,
            recortando: false,
            seleccion: None,
            proporcion: 0,
            menu_proporcion: false,
            menu: None,
            asidero: Default::default(),
            vista: Default::default(),
            fecha: String::new(),
            completa: false,
            ampliar: files::marca("enlarge").is_some_and(|m| m.exists()),
            orden: match files::marca("order").and_then(|m| std::fs::read_to_string(m).ok()).as_deref() {
                Some("date") => files::Orden::Fecha,
                Some("size") => files::Orden::Peso,
                _ => files::Orden::Nombre,
            },
            borrados: Vec::new(),
            toma: None,
            bienvenida: files::marca("welcomed").is_some_and(|m| !m.exists()),
            maximizada: false,
            zoom: 0.0,
            giro: 0.0,
            espejo: false,
            cuentagotas: false,
            color: None,
            comparar: None,
            subtitulos: Vec::new(),
            con_subtitulos: true,
            atajos: false,
            despl: (0.0, 0.0),
            desde: None,
            cargador: carga::Cargador::nuevo(h),
            cuadro: 0,
            pausada: false,
            toca: Instant::now(),
            volumen: recordado.0,
            silencio: recordado.1,
            nombre_nuevo: None,
            repetir: false,
            velocidad: 1.0,
            presentando: None,
            escala: GetDpiForWindow(h) as f32 / 96.0 * ZOOM,
            cabeza: 0.0,
            aspecto: Default::default(),
            idioma: files::idioma_inicial(std::env::args_os().skip(1)),
            ruta_aspecto: files::ruta_apariencia(),
            json_aspecto: String::new(),
            raton: (-1.0, -1.0),
            movido: Instant::now(),
            arrastre: None,
            agarre: None,
            zonas: Vec::new(),
            area_lista: None,
            area_volumen: None,
            area_media: Default::default(),
            ampliacion: 1.0,
            pista_volumen: (0.0, 1.0),
            pista_tiempo: (0.0, 1.0),
            miniaturas: HashMap::new(),
            pedir,
            hechas,
            serie: 0,
            posicion_guardada: Default::default(),
        };
        app.mirar_aspecto();
        let es_video = archivo.as_deref().is_some_and(files::es_video);
        let mut gfx = gfx::Gfx::nuevo(h, es_video)?;
        if !es_video {
            gfx.preparar();
        }
        if let Some(a) = archivo {
            if a.is_dir() {
                app.explorar(Some(a));
            } else {
                app.abrir(&mut gfx, a);
            }
        } else if let Some(d) = files::imagenes() {
            app.explorar(Some(d));
        }
        // Una foto pequeña está en nada: se espera un poco para no enseñar la ventana vacía.
        if matches!(app.contenido, Contenido::Cargando) {
            app.cargador.esperar(Duration::from_millis(80));
            app.poner(&mut gfx);
        }
        ESTADO.with(|e| *e.borrow_mut() = Some(Estado { app, gfx }));
        // Recalcula el marco sin barra de título antes de mostrar.
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
        let _ = ShowWindow(h, SW_SHOWDEFAULT);
        // Se abre como se dejó; sin archivo no, que en completa no habría ni botones a la vista.
        if con_estado(|e| e.app.archivo.is_some()) == Some(true) && files::marca("fullscreen").is_some_and(|m| m.exists()) {
            pantalla_completa(h);
        }
        SetTimer(Some(h), RELOJ, 500, None);
        bucle(h);
    }
    Ok(())
}
