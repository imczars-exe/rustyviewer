//! Decodifica las fotos en un hilo aparte, y por adelantado las vecinas, para que la ventana no espere.

use crate::media::{self, Decodificada};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_CARGADA: u32 = 0x8004;
/// Las vecinas mayores no se adelantan: ocupan 4 bytes por punto mientras esperan.
const MAX_ADELANTO: u64 = 30_000_000;
/// Tras mostrarla, solo se guardan los píxeles de una foto hasta este tamaño.
const MAX_GUARDADA: usize = 128 << 20;

/// Tamaño y fecha: si el archivo cambia, lo decodificado ya no vale.
type Sello = Option<(u64, std::time::SystemTime)>;

fn sello(ruta: &Path) -> Sello {
    let m = std::fs::metadata(ruta).ok()?;
    Some((m.len(), m.modified().ok()?))
}

#[derive(Default)]
struct Cola {
    /// (ruta, es la que se quiere ver).
    pendientes: VecDeque<(PathBuf, bool)>,
    en_curso: Option<PathBuf>,
}

/// `None` en el resultado: no se pudo abrir. `None` entero: no se adelantó por grande.
type Hecha = (PathBuf, Sello, Option<Option<Arc<Decodificada>>>);

pub struct Cargador {
    cola: Arc<(Mutex<Cola>, Condvar)>,
    hechas: mpsc::Receiver<Hecha>,
    guardadas: HashMap<PathBuf, (Sello, Option<Arc<Decodificada>>)>,
}

impl Cargador {
    pub fn nuevo(ventana: HWND) -> Self {
        let cola: Arc<(Mutex<Cola>, Condvar)> = Default::default();
        let (enviar, hechas) = mpsc::channel();
        let (suya, ventana) = (cola.clone(), ventana.0 as isize);
        std::thread::spawn(move || {
            // SAFETY: WIC necesita COM en este hilo.
            unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
            let (cerrojo, aviso) = &*suya;
            loop {
                let mut c = cerrojo.lock().unwrap();
                let (ruta, actual) = loop {
                    match c.pendientes.pop_front() {
                        Some(p) => break p,
                        None => c = aviso.wait(c).unwrap(),
                    }
                };
                c.en_curso = Some(ruta.clone());
                drop(c);
                let antes = sello(&ruta);
                let grande = !actual && media::medidas(&ruta).is_some_and(|(w, h)| w as u64 * h as u64 > MAX_ADELANTO);
                let hecha = (!grande).then(|| media::decodificar(&ruta).ok().map(Arc::new));
                // Se entrega antes de dejar de estar "en curso": así no se pide dos veces.
                if enviar.send((ruta, antes, hecha)).is_err() {
                    return;
                }
                cerrojo.lock().unwrap().en_curso = None;
                // SAFETY: PostMessage es seguro desde cualquier hilo.
                unsafe { _ = PostMessageW(Some(HWND(ventana as *mut _)), WM_CARGADA, WPARAM(0), LPARAM(0)) };
            }
        });
        Self { cola, hechas, guardadas: HashMap::new() }
    }

    /// Lo que hace falta ahora: la actual (si no está ya) y sus vecinas. Sustituye lo pendiente.
    pub fn pedir(&mut self, actual: &Path, vecinas: &[PathBuf]) {
        self.recoger();
        self.guardadas.retain(|p, _| p == actual || vecinas.iter().any(|v| v == p));
        let (cerrojo, aviso) = &*self.cola;
        let mut c = cerrojo.lock().unwrap();
        let en_curso = c.en_curso.clone();
        let falta = |p: &Path, actual: bool| {
            en_curso.as_deref() != Some(p)
                && !self.guardadas.get(p).is_some_and(|(s, d)| *s == sello(p) && (!actual || d.is_some()))
        };
        c.pendientes = std::iter::once((actual, true))
            .chain(vecinas.iter().map(|v| (v.as_path(), false)))
            .filter(|&(p, actual)| falta(p, actual))
            .map(|(p, actual)| (p.to_path_buf(), actual))
            .collect();
        aviso.notify_one();
    }

    fn recoger(&mut self) {
        while let Ok(h) = self.hechas.try_recv() {
            self.guardar(h);
        }
    }

    fn guardar(&mut self, (ruta, antes, hecha): Hecha) {
        // Una vecina descartada por grande queda sin píxeles.
        self.guardadas.insert(ruta, (antes, hecha.map(|d| d.unwrap_or_else(|| Arc::new(Decodificada::Rota)))));
    }

    /// La decodificada, si ya está y el archivo no ha cambiado.
    /// Con `soltar`, los píxeles de las enormes no se quedan en memoria.
    pub fn tomar(&mut self, ruta: &Path, soltar: bool) -> Option<Arc<Decodificada>> {
        self.recoger();
        let (s, d) = self.guardadas.get(ruta)?;
        let d = d.clone().filter(|_| *s == sello(ruta))?;
        if soltar && matches!(&*d, Decodificada::Fija(f) if f.bgra.len() > MAX_GUARDADA) {
            self.guardadas.remove(ruta);
        }
        Some(d)
    }

    /// Espera hasta `tope` a que llegue algo: al arrancar, para no enseñar la ventana vacía si es cosa de nada.
    pub fn esperar(&mut self, tope: Duration) {
        if let Ok(h) = self.hechas.recv_timeout(tope) {
            self.guardar(h);
        }
    }
}
