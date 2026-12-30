//! Visor de fotos y videos nativo: Direct2D, WIC y Media Foundation, sin bibliotecas externas.
#![windows_subsystem = "windows"]

mod files;
mod gfx;
mod media;
mod ui;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;
use ui::Zona;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::MF_MEDIA_ENGINE_EVENT_ERROR;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const ZOOM: f32 = 1.05; // tamaño de toda la interfaz
const RELOJ: usize = 1;
const GIF: usize = 2;

pub enum Contenido {
    Nada,
    Foto(media::Foto),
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
    pub completa: bool,
    pub maximizada: bool,
    pub zoom: f32,
    pub giro: f32,
    pub despl: (f32, f32),
    pub cuadro: usize,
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
    Maximizar,
    Cerrar,
    Completa,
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
        self.arrastre.is_some() || self.movido.elapsed().as_secs_f32() < 2.5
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
        (self.carpetas, self.archivos) = self.carpeta_visible().map(|d| files::listar(&d)).unwrap_or_default();
    }

    fn abrir(&mut self, gfx: &mut gfx::Gfx, ruta: PathBuf) {
        // Soltar primero el video anterior: deja de sonar aunque el nuevo tarde o falle.
        self.contenido = Contenido::Nada;
        // SAFETY: cancela la animación del GIF anterior (si la había).
        unsafe {
            let _ = KillTimer(Some(self.ventana), GIF);
        }
        (self.zoom, self.giro, self.despl, self.cuadro) = (0.0, 0.0, (0.0, 0.0), 0);
        self.bytes = std::fs::metadata(&ruta).ok().map(|m| m.len());
        self.serie += 1;
        if files::es_video(&ruta) && gfx.acelerar() {
            // Las miniaturas eran del dibujo anterior: se vuelven a pedir.
            self.miniaturas.clear();
        }
        let abierto = if files::es_video(&ruta) {
            media::Video::abrir(gfx, self.ventana, &ruta, self.serie, self.volumen, self.silencio).map(Contenido::Video)
        } else {
            media::foto(gfx, &ruta).map(Contenido::Foto)
        };
        self.contenido = abierto.unwrap_or_else(|_| Contenido::Error(files::nombre(&ruta)));
        if let Contenido::Foto(f) = &self.contenido
            && f.cuadros.len() > 1
        {
            // SAFETY: temporizador de la propia ventana.
            unsafe {
                SetTimer(Some(self.ventana), GIF, f.cuadros[0].1, None);
            }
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
        // SAFETY: cambiar el título no reentra en el estado (el mensaje lo atiende DefWindowProc).
        unsafe {
            let _ = SetWindowTextW(self.ventana, &HSTRING::from(titulo));
        }
    }

    fn saltar(&mut self, gfx: &mut gfx::Gfx, paso: isize) {
        let Some(i) = self.posicion() else { return };
        let j = i as isize + paso;
        if let Some(p) = usize::try_from(j).ok().and_then(|j| self.archivos.get(j)) {
            self.abrir(gfx, p.clone());
        }
    }

    fn pausar(&mut self) {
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
            Zona::Alejar => self.zoom = (self.zoom - 0.25).max(-3.0),
            Zona::Acercar => self.zoom = (self.zoom + 0.25).min(5.0),
            Zona::Ajustar => (self.zoom, self.despl) = (0.0, (0.0, 0.0)),
            Zona::Girar => self.giro = (self.giro + 90.0) % 360.0,
            Zona::Pausa => self.pausar(),
            Zona::Silencio => self.poner_volumen(self.volumen, !self.silencio),
            Zona::Volumen | Zona::Tiempo => {
                self.arrastre = Some(zona);
                self.arrastrar();
            }
            Zona::Abrir(p) => self.abrir(gfx, p),
            Zona::Carpeta(d) => self.explorar(d),
            Zona::Nada => {}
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
            self.zoom = (self.zoom + 0.1 * pasos.signum()).clamp(-3.0, 5.0);
        }
    }

    fn tecla(&mut self, gfx: &mut gfx::Gfx, t: VIRTUAL_KEY) -> Option<Accion> {
        let video = match &self.contenido {
            // SAFETY: consulta al motor.
            Contenido::Video(v) => Some(unsafe { v.motor.GetCurrentTime() }),
            _ => None,
        };
        match t {
            VK_LEFT | VK_RIGHT => {
                let paso: isize = if t == VK_LEFT { -1 } else { 1 };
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
            VK_TAB => self.paneles = !self.paneles,
            VK_M => self.poner_volumen(self.volumen, !self.silencio),
            VK_R => self.giro = (self.giro + 90.0) % 360.0,
            VK_F => return Some(Accion::Completa),
            VK_ESCAPE if self.completa => return Some(Accion::Completa),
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
    if !matches!(&app.contenido, Contenido::Video(v) if v.reproduciendo()) {
        repintar(h);
    }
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
        match accion {
            Accion::Minimizar => _ = ShowWindow(h, SW_MINIMIZE),
            Accion::Maximizar => _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }),
            Accion::Cerrar => _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)),
            Accion::Completa => pantalla_completa(h),
        }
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
    // SAFETY: cambia estilo y posición de la propia ventana, sin el estado prestado.
    unsafe {
        let estilo = GetWindowLongPtrW(h, GWL_STYLE) as u32;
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
                if IsZoomed(h).as_bool() {
                    let dpi = GetDpiForWindow(h);
                    let marco = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
                    let r = &mut p.rgrc[0];
                    (r.left, r.top, r.right, r.bottom) = (r.left + marco, r.top + marco, r.right - marco, r.bottom - marco);
                }
                return LRESULT(0);
            }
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
                        a.despl = (a.despl.0 + x - px, a.despl.1 + y - py);
                        a.agarre = Some((x, y));
                    }
                    a.raton = (x, y);
                    a.movido = Instant::now();
                    a.arrastrar();
                    repintar_interfaz(h, a);
                });
                return LRESULT(0);
            }
            WM_MOUSELEAVE | WM_NCMOUSEMOVE => {
                con_estado(|e| {
                    if e.app.raton != (-1.0, -1.0) {
                        e.app.raton = (-1.0, -1.0);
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
                    if let Some(z) = e.app.zona_en(x, y) {
                        return e.app.pulsar(&mut e.gfx, z);
                    }
                    let m = e.app.area_media;
                    if x >= m.left && x < m.right && y >= m.top && y < m.bottom {
                        if msg == WM_LBUTTONDBLCLK {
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
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let pasos = ((w.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
                con_estado(|e| e.app.rueda(pasos));
                repintar(h);
                return LRESULT(0);
            }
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
            WM_TIMER => {
                con_estado(|e| {
                    if w.0 == GIF {
                        if let Contenido::Foto(f) = &e.app.contenido {
                            e.app.cuadro = (e.app.cuadro + 1) % f.cuadros.len();
                            SetTimer(Some(h), GIF, f.cuadros[e.app.cuadro].1, None);
                            repintar(h);
                        }
                    } else if e.app.mirar_aspecto() || (e.app.completa && !e.app.controles_visibles()) {
                        repintar(h);
                    }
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
                if con_estado(|e| e.app.completa && !e.app.controles_visibles()) == Some(true) {
                    SetCursor(None);
                    return LRESULT(1);
                }
            }
            WM_DESTROY => {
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
                Contenido::Video(v) if v.reproduciendo() => {
                    true
                }
                _ => false,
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
                    Contenido::Video(v) => v.hay_cuadro_nuevo(),
                    _ => false,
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
        let redondas = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const redondas).cast(), size_of_val(&redondas) as u32);
        DragAcceptFiles(h, true);

        let (pedir, hechas) = media::hilo_miniaturas(h);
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
            paneles: true,
            completa: false,
            maximizada: false,
            zoom: 0.0,
            giro: 0.0,
            despl: (0.0, 0.0),
            cuadro: 0,
            volumen: 1.0,
            silencio: false,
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
            pista_volumen: (0.0, 1.0),
            pista_tiempo: (0.0, 1.0),
            miniaturas: HashMap::new(),
            pedir,
            hechas,
            serie: 0,
            posicion_guardada: Default::default(),
        };
        app.mirar_aspecto();
        let mut gfx = gfx::Gfx::nuevo(h, archivo.as_deref().is_some_and(files::es_video))?;
        if let Some(a) = archivo {
            if a.is_dir() {
                app.explorar(Some(a));
            } else {
                app.abrir(&mut gfx, a);
            }
        } else if let Some(d) = files::imagenes() {
            app.explorar(Some(d));
        }
        ESTADO.with(|e| *e.borrow_mut() = Some(Estado { app, gfx }));
        // Recalcula el marco sin barra de título antes de mostrar.
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
        let _ = ShowWindow(h, SW_SHOWDEFAULT);
        SetTimer(Some(h), RELOJ, 500, None);
        bucle(h);
    }
    Ok(())
}
