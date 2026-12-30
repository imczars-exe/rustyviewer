//! Argumentos, carpetas y apariencia de rustyfiles: todo lo que no dibuja.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, KF_FLAG_DEFAULT, SHGetKnownFolderPath, StrCmpLogicalW};
use windows::core::HSTRING;

pub const IMAGENES: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "bmp"];
pub const VIDEOS: &[&str] = &["mp4", "mkv", "mov", "avi", "webm"];

pub fn extension(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn es_video(p: &Path) -> bool {
    VIDEOS.contains(&extension(p).as_str())
}

pub fn nombre(p: &Path) -> String {
    p.file_name().map_or_else(|| p.to_string_lossy().trim_end_matches('\\').to_string(), |n| n.to_string_lossy().into_owned())
}

/// El archivo a abrir entre los argumentos. rustyfiles lanza sus complementos con
/// `--theme x --lang y`: esas opciones (y cualquier otra desconocida) se ignoran.
pub fn archivo_de(mut args: impl Iterator<Item = OsString>) -> Option<OsString> {
    while let Some(a) = args.next() {
        match a.to_str() {
            Some("--theme" | "--lang") => _ = args.next(),
            Some(o) if o.starts_with("--") => {}
            _ => return Some(a),
        }
    }
    None
}

/// Orden del Explorador: "foto2" antes que "foto10".
fn ordenar(v: &mut [PathBuf]) {
    v.sort_by(|a, b| {
        let (a, b) = (HSTRING::from(nombre(a).as_str()), HSTRING::from(nombre(b).as_str()));
        // SAFETY: cadenas terminadas en nulo y vivas durante la llamada.
        unsafe { StrCmpLogicalW(&a, &b) }.cmp(&0)
    });
}

/// Subcarpetas y fotos/videos de una carpeta.
pub fn listar(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut carpetas, mut archivos) = (Vec::new(), Vec::new());
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let Ok(tipo) = e.file_type() else { continue };
        if tipo.is_dir() {
            if !nombre(&p).starts_with(['.', '$']) {
                carpetas.push(p);
            }
        } else if IMAGENES.contains(&extension(&p).as_str()) || es_video(&p) {
            archivos.push(p);
        }
    }
    ordenar(&mut carpetas);
    ordenar(&mut archivos);
    (carpetas, archivos)
}

/// Carpetas visitadas, para los botones de atrás y adelante.
#[derive(Default)]
pub struct Historial {
    carpetas: Vec<PathBuf>,
    actual: usize,
}

impl Historial {
    /// Visitar una carpeta nueva descarta lo que había por delante.
    pub fn anotar(&mut self, dir: PathBuf) {
        if self.carpetas.get(self.actual) != Some(&dir) {
            self.carpetas.truncate(self.actual + 1);
            self.carpetas.push(dir);
            self.actual = self.carpetas.len() - 1;
        }
    }

    pub fn puede(&self, paso: isize) -> bool {
        self.actual.checked_add_signed(paso).is_some_and(|i| i < self.carpetas.len())
    }

    pub fn mover(&mut self, paso: isize) -> Option<PathBuf> {
        if !self.puede(paso) {
            return None;
        }
        self.actual = self.actual.wrapping_add_signed(paso);
        Some(self.carpetas[self.actual].clone())
    }
}

/// La carpeta "Imágenes" del usuario, esté donde esté (también en OneDrive).
pub fn imagenes() -> Option<PathBuf> {
    // SAFETY: Windows devuelve una cadena que hay que liberar.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok()?;
        let ruta = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0.cast()));
        ruta
    }
}

/// Textos de la interfaz. Los idiomas sin traducción se muestran en inglés.
pub struct Textos {
    pub archivos: &'static str,
    pub vacia: &'static str,
    pub de: &'static str,
    pub arrastra: &'static str,
    pub no_abre: &'static str,
}

pub const INGLES: Textos = Textos {
    archivos: "Files",
    vacia: "No photos or videos",
    de: "of",
    arrastra: "Drop a photo or video here",
    no_abre: "Windows can't open",
};

pub const ESPANOL: Textos = Textos {
    archivos: "Archivos",
    vacia: "Sin fotos ni videos",
    de: "de",
    arrastra: "Arrastra aquí una foto o un video",
    no_abre: "Windows no puede abrir",
};

pub const COREANO: Textos = Textos {
    archivos: "파일",
    vacia: "사진 또는 동영상이 없습니다",
    de: "/",
    arrastra: "사진이나 동영상을 여기에 놓으세요",
    no_abre: "Windows에서 열 수 없는 파일:",
};

/// El idioma principal decide la traducción; los demás usan inglés.
pub fn textos(codigo: &str) -> &'static Textos {
    match codigo.split(['-', '_']).next() {
        Some(c) if c.eq_ignore_ascii_case("es") => &ESPANOL,
        Some(c) if c.eq_ignore_ascii_case("ko") => &COREANO,
        _ => &INGLES,
    }
}

/// Identificador de idioma primario de Windows, sin la subregión.
fn textos_windows(idioma: u16) -> &'static Textos {
    match idioma & 0x3FF {
        0x0A => &ESPANOL,
        0x12 => &COREANO,
        _ => &INGLES,
    }
}

/// Sin apariencia de rustyfiles: el `--lang` del lanzamiento o, si es "system", el de Windows.
pub fn idioma_inicial(args: impl Iterator<Item = OsString>) -> &'static Textos {
    let pedido = args.skip_while(|a| a != "--lang").nth(1).and_then(|a| a.into_string().ok());
    match pedido.as_deref() {
        Some(c) if c != "system" => textos(c),
        // SAFETY: consulta sin parámetros.
        _ => textos_windows(unsafe { GetUserDefaultUILanguage() }),
    }
}

pub fn reloj(segundos: f64) -> String {
    let t = if segundos.is_finite() { segundos.max(0.0) as u64 } else { 0 };
    let (h, m, s) = (t / 3600, t / 60 % 60, t % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

/// Dónde está la apariencia de rustyfiles: la que indica al lanzar el complemento, dos carpetas
/// por encima del ejecutable o la del rustyfiles instalado en este PC.
pub fn ruta_apariencia() -> Option<PathBuf> {
    std::env::var_os("RUSTYFILES_LOOK").map(PathBuf::from).or_else(|| {
        let junto = std::env::current_exe().ok().and_then(|e| Some(e.ancestors().nth(3)?.join("look.json")));
        let instalado = std::env::var_os("LOCALAPPDATA")
            .map(|d| PathBuf::from(d).join("rustyfiles-addons").join("look.json"));
        [junto, instalado].into_iter().flatten().find(|look| look.is_file())
    })
}

pub type Rgb = [f32; 3];

fn hex(h: u32) -> Rgb {
    [16, 8, 0].map(|d| ((h >> d) & 255) as f32 / 255.0)
}

/// "#RRGGBB[AA]" mezclado sobre un fondo opaco.
fn mezclar(texto: Option<&str>, abajo: Rgb) -> Rgb {
    let Some(t) = texto.and_then(|t| t.strip_prefix('#')).filter(|t| t.len() == 6 || t.len() == 8) else {
        return abajo;
    };
    let Ok(n) = u32::from_str_radix(t, 16) else { return abajo };
    let (rgb, a) = if t.len() == 8 { (n >> 8, (n & 255) as f32 / 255.0) } else { (n, 1.0) };
    let c = hex(rgb);
    std::array::from_fn(|i| c[i] * a + abajo[i] * (1.0 - a))
}

#[derive(Clone)]
pub struct Aspecto {
    pub fondo: Rgb,
    pub barra: Rgb,
    pub hover: Rgb,
    pub elegido: Rgb,
    pub borde: Rgb,
    pub tenue: Rgb,
    pub texto: Rgb,
    pub acento: Rgb,
    pub letra: String,
    pub escala_texto: f32,
    /// Idioma de rustyfiles, si lo dice.
    pub textos: Option<&'static Textos>,
}

impl Default for Aspecto {
    fn default() -> Self {
        Self {
            fondo: hex(0x000000),
            barra: hex(0x0A0A0A),
            hover: hex(0x161616),
            elegido: hex(0x222222),
            borde: hex(0x262626),
            tenue: hex(0x9A9A9A),
            texto: hex(0xDCDCDC),
            acento: hex(0x5AA7E6),
            letra: "Segoe UI".into(),
            escala_texto: 1.0,
            textos: None,
        }
    }
}

impl Aspecto {
    /// `None` si el JSON está a medio escribir o es de otra versión.
    pub fn de_json(json: &str) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_str(json).ok()?;
        if v["version"] != 1 || !v["colors"].is_object() {
            return None;
        }
        let c = |k: &str| v["colors"][k].as_str();
        let base = if v["theme"] == "light" { hex(0xFFFFFF) } else { hex(0x000000) };
        // "window" va sobre el material de Windows, que aquí no existe: se toma opaco.
        let ventana = mezclar(c("window").and_then(|w| w.get(..7)), base);
        let fondo = mezclar(c("content"), ventana);
        let barra = mezclar(c("card"), fondo);
        let d = Self::default();
        Some(Self {
            fondo,
            barra,
            hover: mezclar(c("hover"), barra),
            elegido: mezclar(c("selection"), barra),
            borde: mezclar(c("border"), barra),
            tenue: mezclar(c("text_secondary"), barra),
            texto: mezclar(c("text"), barra),
            acento: mezclar(c("accent"), barra),
            letra: v["font"].as_str().filter(|f| !f.is_empty()).map_or(d.letra, str::to_string),
            textos: v["language"].as_str().filter(|l| !l.is_empty() && *l != "system").map(textos),
            escala_texto: (v["text_percent"].as_f64().unwrap_or(100.0) as f32 / 100.0).clamp(0.5, 2.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idioma() {
        let de = |a: &[&str]| idioma_inicial(a.iter().map(OsString::from)).de;
        assert_eq!((de(&["--lang", "es-419"]), de(&["--lang", "tr", "a.png"])), ("de", "of"));
        let a = Aspecto::de_json(r#"{"version":1,"language":"es","colors":{}}"#).unwrap();
        assert_eq!(a.textos.map(|t| t.archivos), Some("Archivos"));
    }

    #[test]
    fn idioma_coreano() {
        for codigo in ["ko", "ko-KR", "KO_kr", "kO-kR"] {
            let t = textos(codigo);
            assert_eq!(
                (t.archivos, t.vacia, t.de, t.arrastra, t.no_abre),
                ("파일", "사진 또는 동영상이 없습니다", "/", "사진이나 동영상을 여기에 놓으세요", "Windows에서 열 수 없는 파일:")
            );
        }
        assert_eq!(textos_windows(0x0412).archivos, "파일");
        assert_eq!(textos_windows(0x0c0a).archivos, "Archivos");
        assert_eq!(textos_windows(0x0409).archivos, "Files");
        assert_eq!(textos("kok-IN").archivos, "Files");
        assert_eq!(idioma_inicial(["--lang", "ko-KR"].map(OsString::from).into_iter()).archivos, "파일");
        let a = Aspecto::de_json(r#"{"version":1,"language":"ko-KR","colors":{}}"#).unwrap();
        assert_eq!(a.textos.map(|t| t.archivos), Some("파일"));
        let a = Aspecto::de_json(r#"{"version":1,"language":"system","colors":{}}"#).unwrap();
        assert!(a.textos.is_none());
    }

    #[test]
    fn atras_y_adelante() {
        let mut h = Historial::default();
        for d in ["a", "b", "b", "c"] {
            h.anotar(d.into());
        }
        assert_eq!((h.mover(-1), h.mover(-1), h.mover(-1)), (Some("b".into()), Some("a".into()), None));
        assert_eq!(h.mover(1), Some("b".into()));
        h.anotar("d".into());
        assert!(!h.puede(1) && h.puede(-1));
    }

    #[test]
    fn ignora_las_opciones_de_rustyfiles() {
        let archivo = |a: &[&str]| archivo_de(a.iter().map(OsString::from));
        assert_eq!(archivo(&["--theme", "dark", "--lang", "es"]), None);
        assert_eq!(archivo(&["--theme", "dark", "--otra", "a.png"]), Some("a.png".into()));
    }

    #[test]
    fn orden_formatos_reloj_y_colores() {
        let mut v = vec![PathBuf::from("f10.png"), PathBuf::from("F2.png")];
        ordenar(&mut v);
        assert_eq!(v[0], PathBuf::from("F2.png"));
        assert!(es_video(Path::new("a.MKV")) && !es_video(Path::new("a.ts")));
        assert_eq!((reloj(75.0), reloj(3661.0), reloj(f64::NAN)), ("01:15".into(), "1:01:01".into(), "00:00".into()));
        let a = Aspecto::de_json(r##"{"version":1,"theme":"light","colors":{"content":"#00000000","window":"#FFFFFF66","text":"#000000"}}"##).unwrap();
        assert_eq!((a.fondo, a.texto), ([1.0; 3], [0.0; 3]));
        assert!(Aspecto::de_json("{\"version\":1,").is_none());
    }
}
