//! Argumentos, carpetas y apariencia de rustyfiles: todo lo que no dibuja.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, KF_FLAG_DEFAULT, SHGetKnownFolderPath, StrCmpLogicalW};
use windows::core::HSTRING;

pub const IMAGENES: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "avif", "bmp", "heic", "heif", "tif", "tiff", "ico", "jxl", "psd", "svg", "cr2", "cr3", "nef", "arw", "dng", "orf", "rw2", "raf", "pef", "srw"];
/// De cámara: Windows los abre con su extensión gratuita de imágenes RAW.
pub const RAW: &[&str] = &["cr2", "cr3", "nef", "arw", "dng", "orf", "rw2", "raf", "pef", "srw"];
pub const VIDEOS: &[&str] = &["mp4", "mkv", "mov", "avi", "webm"];
pub const AUDIOS: &[&str] = &["mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "wma"];

pub fn extension(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn es_video(p: &Path) -> bool {
    VIDEOS.contains(&extension(p).as_str())
}

pub fn es_audio(p: &Path) -> bool {
    AUDIOS.contains(&extension(p).as_str())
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

/// El archivo de al lado, dando la vuelta en los extremos. `None` si no hay otro.
pub fn vecino(i: usize, paso: isize, total: usize) -> Option<usize> {
    let j = (i as isize + paso).rem_euclid(total.max(1) as isize) as usize;
    (total > 1 && j != i).then_some(j)
}

/// Los recuerdos del visor son archivos vacíos: `fullscreen` (se dejó en pantalla completa) y
/// `welcomed` (ya se contestó el aviso de la primera vez).
pub fn marca(nombre: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("rustyviewer").join(nombre))
}

// Si no se puede escribir, solo se pierde el recuerdo.
pub fn recordar(marca: &Path, si: bool) {
    if !si {
        let _ = std::fs::remove_file(marca);
    } else if let Some(dir) = marca.parent() {
        let _ = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(marca, []));
    }
}

/// La misma ruta con otro nombre (la extensión se conserva). `None` si el nombre no sirve.
pub fn renombrado(ruta: &Path, nombre: &str) -> Option<PathBuf> {
    let nombre = nombre.trim();
    let prohibido = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    if nombre.is_empty() || nombre.ends_with('.') || nombre.chars().any(prohibido) {
        return None;
    }
    let ext = ruta.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    Some(ruta.with_file_name(format!("{nombre}{ext}")))
}

/// Cambia el nombre sin pisar otro archivo (solo cambiar mayúsculas sí vale).
pub fn renombrar(de: &Path, a: &Path) -> std::io::Result<()> {
    let mismo = de.as_os_str().to_string_lossy().to_lowercase() == a.as_os_str().to_string_lossy().to_lowercase();
    if !mismo && a.try_exists()? {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(de, a)
}

/// Un renglón editable. `todo`: está todo seleccionado y lo que se escriba lo sustituye.
pub struct Campo {
    pub letras: Vec<char>,
    pub cursor: usize,
    pub todo: bool,
}

impl Campo {
    pub fn new(s: &str) -> Self {
        let letras: Vec<char> = s.chars().collect();
        Self { cursor: letras.len(), letras, todo: true }
    }

    pub fn texto(&self) -> String {
        self.letras.iter().collect()
    }

    fn vaciar_si_todo(&mut self) -> bool {
        let todo = std::mem::take(&mut self.todo);
        if todo {
            self.letras.clear();
            self.cursor = 0;
        }
        todo
    }

    pub fn escribir(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        self.vaciar_si_todo();
        if self.letras.len() < 200 {
            self.letras.insert(self.cursor, c);
            self.cursor += 1;
        }
    }

    pub fn retroceso(&mut self) {
        if !self.vaciar_si_todo() && self.cursor > 0 {
            self.cursor -= 1;
            self.letras.remove(self.cursor);
        }
    }

    pub fn suprimir(&mut self) {
        if !self.vaciar_si_todo() && self.cursor < self.letras.len() {
            self.letras.remove(self.cursor);
        }
    }

    pub fn mover(&mut self, a: usize) {
        self.todo = false;
        self.cursor = a.min(self.letras.len());
    }
}

/// El cuadro que Windows apunta en `System.Photo.Orientation` para un giro a la derecha.
pub fn orientacion(giro: f32, espejo: bool) -> u16 {
    let i = (giro / 90.0).round() as usize % 4;
    if espejo { [2, 5, 4, 7][i] } else { [1, 6, 3, 8][i] }
}

/// La postura que apunta una foto: giro y, después, volteo de lado a lado.
pub fn de_orientacion(o: u32) -> (f32, bool) {
    match o {
        2 => (0.0, true),
        3 => (180.0, false),
        4 => (180.0, true),
        5 => (90.0, true),
        6 => (90.0, false),
        7 => (270.0, true),
        8 => (270.0, false),
        _ => (0.0, false),
    }
}

/// Junta lo que apunta la cámara con lo que se ha girado y volteado al verla.
pub fn componer(camara: (f32, bool), giro: f32, espejo: bool) -> (f32, bool) {
    // Sobre una foto ya volteada, girar a un lado es girar al otro antes de voltear.
    let giro = if camara.1 { -giro } else { giro };
    ((camara.0 + giro).rem_euclid(360.0), camara.1 ^ espejo)
}

/// El punto de la foto (en fracciones) que se ve en `(x, y)` de la foto tal como se muestra.
pub fn en_original(x: f32, y: f32, giro: f32, espejo: bool) -> (f32, f32) {
    let x = if espejo { 1.0 - x } else { x };
    match (giro / 90.0).round() as i32 % 4 {
        1 => (y, 1.0 - x),
        2 => (1.0 - x, 1.0 - y),
        3 => (1.0 - y, x),
        _ => (x, y),
    }
}

/// La velocidad siguiente del video, en bucle.
pub fn otra_velocidad(v: f64) -> f64 {
    const TODAS: [f64; 5] = [0.5, 1.0, 1.25, 1.5, 2.0];
    TODAS.into_iter().find(|&x| x > v + 0.01).unwrap_or(TODAS[0])
}

/// El volumen guardado ("0.5 1" = a la mitad y en silencio); lo ilegible se ignora.
pub fn leer_volumen(s: &str) -> Option<(f64, bool)> {
    let (v, m) = s.trim().split_once(' ')?;
    let v: f64 = v.parse().ok().filter(|v: &f64| (0.0..=1.0).contains(v))?;
    Some((v, m == "1"))
}

/// Cómo se ordenan los archivos de la carpeta.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Orden {
    #[default]
    Nombre,
    /// Lo más reciente primero.
    Fecha,
    /// Lo más pesado primero.
    Peso,
}

impl Orden {
    pub fn siguiente(self) -> Self {
        match self {
            Self::Nombre => Self::Fecha,
            Self::Fecha => Self::Peso,
            Self::Peso => Self::Nombre,
        }
    }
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
pub fn listar(dir: &Path, orden: Orden) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut carpetas, mut archivos) = (Vec::new(), Vec::new());
    // Lo que pide el orden por fecha o peso ya viene al leer la carpeta: no cuesta nada más.
    let mut claves = std::collections::HashMap::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let Ok(tipo) = e.file_type() else { continue };
        if tipo.is_dir() {
            if !nombre(&p).starts_with(['.', '$']) {
                carpetas.push(p);
            }
        } else if IMAGENES.contains(&extension(&p).as_str()) || es_video(&p) || es_audio(&p) {
            if orden != Orden::Nombre
                && let Ok(m) = e.metadata()
            {
                claves.insert(p.clone(), if orden == Orden::Fecha { std::os::windows::fs::MetadataExt::last_write_time(&m) } else { m.len() });
            }
            archivos.push(p);
        }
    }
    ordenar(&mut carpetas);
    ordenar(&mut archivos);
    if orden != Orden::Nombre {
        archivos.sort_by_key(|p| std::cmp::Reverse(claves.get(p).copied().unwrap_or(0)));
    }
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
    pub info: &'static str,
    pub nombre: &'static str,
    pub fecha: &'static str,
    pub medidas: &'static str,
    pub peso: &'static str,
    pub carpeta: &'static str,
    pub copiar: &'static str,
    pub ubicacion: &'static str,
    pub recorte: &'static str,
    pub guardar: &'static str,
    pub cancelar: &'static str,
    pub libre: &'static str,
    pub original: &'static str,
    pub cuadrado: &'static str,
    pub no_guarda: &'static str,
    pub compartir: &'static str,
    pub copiar_imagen: &'static str,
    pub abrir_con: &'static str,
    pub girar: &'static str,
    pub recortar: &'static str,
    pub fondo: &'static str,
    pub borrar: &'static str,
    pub predeterminado: &'static str,
    pub ampliar: &'static str,
    pub pregunta: &'static str,
    pub nota: &'static str,
    pub elegir: &'static str,
    pub ahora_no: &'static str,
    pub renombrar: &'static str,
    pub guardar_giro: &'static str,
    pub presentacion: &'static str,
    pub no_renombra: &'static str,
    pub fallo: &'static str,
    pub atras: &'static str,
    pub adelante: &'static str,
    pub anterior: &'static str,
    pub siguiente: &'static str,
    pub alejar: &'static str,
    pub acercar: &'static str,
    pub ajustar: &'static str,
    pub completa: &'static str,
    pub pausa: &'static str,
    pub silencio: &'static str,
    pub repetir: &'static str,
    pub atajos: &'static str,
    pub lista_atajos: &'static [(&'static str, &'static str)],
    pub guardar_como: &'static str,
    pub tamano_nuevo: &'static str,
    pub toda_carpeta: &'static str,
    pub convertidas: &'static str,
    pub fallidas: &'static str,
    pub voltear: &'static str,
    pub cuentagotas: &'static str,
    pub comparar: &'static str,
    pub cuadro: &'static str,
    pub guardar_cuadro: &'static str,
    pub orden_nombre: &'static str,
    pub orden_fecha: &'static str,
    pub orden_peso: &'static str,
    pub imprimir: &'static str,
    pub camara: &'static str,
    pub tomada: &'static str,
    pub exposicion: &'static str,
    pub titulo: &'static str,
    pub artista: &'static str,
    pub album: &'static str,
}

pub const INGLES: Textos = Textos {
    archivos: "Files",
    vacia: "No photos or videos",
    de: "of",
    arrastra: "Drop a photo or video here",
    no_abre: "Windows can't open",
    info: "Info",
    nombre: "File name",
    fecha: "Modified",
    medidas: "Dimensions",
    peso: "Size",
    carpeta: "Folder",
    copiar: "Copy path",
    ubicacion: "Open location",
    recorte: "crop",
    guardar: "Save copy",
    cancelar: "Cancel",
    libre: "Freeform",
    original: "Original",
    cuadrado: "Square",
    no_guarda: "The cropped copy could not be saved.",
    compartir: "Share",
    copiar_imagen: "Copy",
    abrir_con: "Open with…",
    girar: "Rotate",
    recortar: "Crop",
    fondo: "Set as wallpaper",
    borrar: "Delete",
    predeterminado: "Set as default viewer",
    ampliar: "Enlarge small images",
    pregunta: "Use rustyviewer for your photos and videos?",
    nota: "Windows will ask you to confirm each format",
    elegir: "Choose",
    ahora_no: "Not now",
    renombrar: "Rename",
    guardar_giro: "Save rotation",
    presentacion: "Slideshow",
    atras: "Back",
    adelante: "Forward",
    anterior: "Previous",
    siguiente: "Next",
    alejar: "Zoom out",
    acercar: "Zoom in",
    ajustar: "Fit to window",
    completa: "Full screen",
    pausa: "Play or pause",
    silencio: "Mute",
    repetir: "Repeat",
    no_renombra: "Could not rename the file.",
    fallo: "Windows could not do that.",
    orden_nombre: "Sort: name",
    orden_fecha: "Sort: date",
    orden_peso: "Sort: size",
    imprimir: "Print",
    camara: "Camera",
    tomada: "Taken",
    exposicion: "Exposure",
    titulo: "Title",
    artista: "Artist",
    album: "Album",
    cuadro: "frame",
    guardar_cuadro: "Save frame",
    guardar_como: "Save as…",
    tamano_nuevo: "Size",
    toda_carpeta: "Every photo in the folder (keeping their names)",
    convertidas: "Converted",
    fallidas: "Failed",
    voltear: "Flip",
    cuentagotas: "Pick a color",
    comparar: "Compare",
    atajos: "Shortcuts",
    lista_atajos: &[
        ("← →", "Previous / next"),
        ("Wheel  + −", "Zoom"),
        ("0  ·  Ctrl+1", "Fit / 100 %"),
        ("F", "Full screen"),
        ("I", "Info"),
        ("R  ·  H V", "Rotate / flip"),
        ("C", "Crop"),
        ("P", "Pick a color"),
        ("D", "Compare"),
        ("O", "Sort"),
        ("F5", "Slideshow"),
        ("Tab", "Folder list"),
        ("F2", "Rename"),
        ("Del  ·  Ctrl+Z", "Delete / undo"),
        ("Ctrl+C  ·  Ctrl+V", "Copy / paste"),
        ("Ctrl+S", "Save rotation / frame"),
        ("Ctrl+Shift+S", "Save as"),
        ("Ctrl+P", "Print"),
        ("Space", "Play / pause"),
        ("↑ ↓  ·  M", "Volume / mute"),
        (",  .", "Frame by frame"),
        ("L  ·  T", "Repeat / subtitles"),
        ("F1", "This list"),
        ("Esc  ·  Q", "Close / quit"),
    ],
};

pub const ESPANOL: Textos = Textos {
    archivos: "Archivos",
    vacia: "Sin fotos ni videos",
    de: "de",
    arrastra: "Arrastra aquí una foto o un video",
    no_abre: "Windows no puede abrir",
    info: "Información",
    nombre: "Nombre",
    fecha: "Modificado",
    medidas: "Medidas",
    peso: "Tamaño",
    carpeta: "Carpeta",
    copiar: "Copiar ruta",
    ubicacion: "Abrir ubicación",
    recorte: "recorte",
    guardar: "Guardar copia",
    cancelar: "Cancelar",
    libre: "Libre",
    original: "Original",
    cuadrado: "Cuadrado",
    no_guarda: "No se pudo guardar el recorte.",
    compartir: "Compartir",
    copiar_imagen: "Copiar",
    abrir_con: "Abrir con…",
    girar: "Girar",
    recortar: "Recortar",
    fondo: "Fondo de pantalla",
    borrar: "Eliminar",
    predeterminado: "Visor predeterminado",
    ampliar: "Agrandar pequeñas",
    pregunta: "¿Usar rustyviewer para tus fotos y videos?",
    nota: "Windows te pedirá confirmar cada formato",
    elegir: "Elegir",
    ahora_no: "Ahora no",
    renombrar: "Renombrar",
    guardar_giro: "Guardar giro",
    presentacion: "Presentación",
    atras: "Atrás",
    adelante: "Adelante",
    anterior: "Anterior",
    siguiente: "Siguiente",
    alejar: "Alejar",
    acercar: "Acercar",
    ajustar: "Ajustar a la ventana",
    completa: "Pantalla completa",
    pausa: "Reproducir o pausar",
    silencio: "Silenciar",
    repetir: "Repetir",
    no_renombra: "No se pudo cambiar el nombre.",
    fallo: "Windows no pudo hacerlo.",
    orden_nombre: "Orden: nombre",
    orden_fecha: "Orden: fecha",
    orden_peso: "Orden: tamaño",
    imprimir: "Imprimir",
    camara: "Cámara",
    tomada: "Tomada",
    exposicion: "Exposición",
    titulo: "Título",
    artista: "Artista",
    album: "Álbum",
    cuadro: "cuadro",
    guardar_cuadro: "Guardar cuadro",
    guardar_como: "Guardar como…",
    tamano_nuevo: "Tamaño",
    toda_carpeta: "Todas las fotos de la carpeta (con sus nombres)",
    convertidas: "Convertidas",
    fallidas: "Con error",
    voltear: "Voltear",
    cuentagotas: "Cuentagotas",
    comparar: "Comparar",
    atajos: "Atajos",
    lista_atajos: &[
        ("← →", "Anterior / siguiente"),
        ("Rueda  + −", "Acercar / alejar"),
        ("0  ·  Ctrl+1", "Ajustar / 100 %"),
        ("F", "Pantalla completa"),
        ("I", "Información"),
        ("R  ·  H V", "Girar / voltear"),
        ("C", "Recortar"),
        ("P", "Cuentagotas"),
        ("D", "Comparar"),
        ("O", "Cambiar el orden"),
        ("F5", "Presentación"),
        ("Tab", "Lista de la carpeta"),
        ("F2", "Renombrar"),
        ("Supr  ·  Ctrl+Z", "Borrar / deshacer"),
        ("Ctrl+C  ·  Ctrl+V", "Copiar / pegar"),
        ("Ctrl+S", "Guardar giro / cuadro"),
        ("Ctrl+Mayús+S", "Guardar como"),
        ("Ctrl+P", "Imprimir"),
        ("Espacio", "Reproducir / pausa"),
        ("↑ ↓  ·  M", "Volumen / silencio"),
        (",  .", "Cuadro a cuadro"),
        ("L  ·  T", "Repetir / subtítulos"),
        ("F1", "Esta lista"),
        ("Esc  ·  Q", "Cerrar / salir"),
    ],
};

pub const COREANO: Textos = Textos {
    archivos: "파일",
    vacia: "사진 또는 동영상이 없습니다",
    de: "/",
    arrastra: "사진이나 동영상을 여기에 놓으세요",
    no_abre: "Windows에서 열 수 없는 파일:",
    info: "정보",
    nombre: "파일 이름",
    fecha: "수정한 날짜",
    medidas: "크기(픽셀)",
    peso: "파일 크기",
    carpeta: "폴더",
    copiar: "경로 복사",
    ubicacion: "파일 위치 열기",
    recorte: "자르기",
    guardar: "사본 저장",
    cancelar: "취소",
    libre: "자유형",
    original: "원본",
    cuadrado: "정사각형",
    no_guarda: "자른 사본을 저장할 수 없습니다.",
    compartir: "공유",
    copiar_imagen: "복사",
    abrir_con: "연결 프로그램…",
    girar: "회전",
    recortar: "자르기",
    fondo: "배경 화면으로 설정",
    borrar: "삭제",
    predeterminado: "기본 뷰어로 설정",
    ampliar: "작은 이미지 확대",
    pregunta: "사진과 동영상을 rustyviewer로 여시겠습니까?",
    nota: "Windows에서 형식마다 확인해야 합니다",
    elegir: "선택",
    ahora_no: "나중에",
    renombrar: "이름 바꾸기",
    guardar_giro: "회전 저장",
    presentacion: "슬라이드 쇼",
    atras: "뒤로",
    adelante: "앞으로",
    anterior: "이전",
    siguiente: "다음",
    alejar: "축소",
    acercar: "확대",
    ajustar: "창에 맞추기",
    completa: "전체 화면",
    pausa: "재생/일시 중지",
    silencio: "음소거",
    repetir: "반복",
    no_renombra: "이름을 바꿀 수 없습니다.",
    fallo: "Windows에서 작업을 수행할 수 없습니다.",
    orden_nombre: "정렬: 이름",
    orden_fecha: "정렬: 날짜",
    orden_peso: "정렬: 크기",
    imprimir: "인쇄",
    camara: "카메라",
    tomada: "촬영한 날짜",
    exposicion: "노출",
    titulo: "제목",
    artista: "아티스트",
    album: "앨범",
    cuadro: "프레임",
    guardar_cuadro: "프레임 저장",
    guardar_como: "다른 이름으로 저장…",
    tamano_nuevo: "크기",
    toda_carpeta: "폴더의 모든 사진 (이름 유지)",
    convertidas: "변환됨",
    fallidas: "실패",
    voltear: "좌우 반전",
    cuentagotas: "색상 추출",
    comparar: "비교",
    atajos: "단축키",
    lista_atajos: &[
        ("← →", "이전 / 다음"),
        ("휠  + −", "확대 / 축소"),
        ("0  ·  Ctrl+1", "맞춤 / 100 %"),
        ("F", "전체 화면"),
        ("I", "정보"),
        ("R  ·  H V", "회전 / 반전"),
        ("C", "자르기"),
        ("P", "색상 추출"),
        ("D", "비교"),
        ("O", "정렬 바꾸기"),
        ("F5", "슬라이드 쇼"),
        ("Tab", "폴더 목록"),
        ("F2", "이름 바꾸기"),
        ("Del  ·  Ctrl+Z", "삭제 / 취소"),
        ("Ctrl+C  ·  Ctrl+V", "복사 / 붙여넣기"),
        ("Ctrl+S", "회전 / 프레임 저장"),
        ("Ctrl+Shift+S", "다른 이름으로 저장"),
        ("Ctrl+P", "인쇄"),
        ("Space", "재생 / 일시정지"),
        ("↑ ↓  ·  M", "볼륨 / 음소거"),
        (",  .", "프레임 이동"),
        ("L  ·  T", "반복 / 자막"),
        ("F1", "이 목록"),
        ("Esc  ·  Q", "닫기 / 종료"),
    ],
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

/// Imagen para el portapapeles (CF_DIB de 32 bits, de abajo arriba) a partir de BGRA premultiplicado.
/// La transparencia se pega sobre blanco: muchos programas la pintarían de negro.
pub fn dib(ancho: u32, alto: u32, bgra: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(40 + bgra.len());
    for n in [40, ancho, alto, 1 | 32 << 16, 0, ancho * alto * 4, 0, 0, 0, 0] {
        v.extend(n.to_le_bytes());
    }
    for fila in bgra.chunks_exact(ancho as usize * 4).rev() {
        for p in fila.chunks_exact(4) {
            let blanco = 255 - p[3];
            v.extend([p[0].saturating_add(blanco), p[1].saturating_add(blanco), p[2].saturating_add(blanco), 255]);
        }
    }
    v
}

pub fn peso(b: u64) -> String {
    if b >= 1 << 20 { format!("{:.1} MB", b as f64 / 1048576.0) } else { format!("{} KB", b.div_ceil(1024)) }
}

/// "foto (recorte).png", sin pisar nada. Lo que Windows no sabe escribir sale en PNG.
pub fn destino_recorte(origen: &Path, palabra: &str) -> PathBuf {
    let base = origen.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = extension(origen);
    let ext = if ["png", "jpg", "jpeg", "bmp", "tif", "tiff"].contains(&ext.as_str()) { ext.as_str() } else { "png" };
    let mut n = 1;
    loop {
        let numero = if n == 1 { String::new() } else { format!(" {n}") };
        let destino = origen.with_file_name(format!("{base} ({palabra}{numero}).{ext}"));
        if !destino.exists() {
            return destino;
        }
        n += 1;
    }
}

/// Selección en fracciones (dos esquinas en cualquier orden) → x, y, ancho y alto en píxeles.
pub fn en_pixeles(s: [f32; 4], ancho: u32, alto: u32) -> (u32, u32, u32, u32) {
    let tramo = |a: f32, b: f32, total: u32| {
        let ini = ((a.min(b).clamp(0.0, 1.0) * total as f32).round() as u32).min(total.saturating_sub(1));
        let fin = ((a.max(b).clamp(0.0, 1.0) * total as f32).round() as u32).clamp(ini + 1, total.max(ini + 1));
        (ini, fin - ini)
    };
    let ((x, w), (y, h)) = (tramo(s[0], s[2], ancho), tramo(s[1], s[3], alto));
    (x, y, w, h)
}

/// Proporciones del menú, después de libre, original y cuadrado.
pub const PROPORCIONES: [(u32, u32); 12] =
    [(9, 16), (16, 9), (4, 5), (5, 4), (3, 4), (4, 3), (2, 3), (3, 2), (5, 7), (7, 5), (1, 2), (2, 1)];

/// 800×600 → (4, 3).
pub fn reducida(a: u32, b: u32) -> (u32, u32) {
    let (mut x, mut y) = (a, b);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    (a / x.max(1), b / x.max(1))
}

/// La selección más grande, centrada, con ancho/alto = `r` (en fracciones de la foto).
pub fn recorte_centrado(r: f32) -> [f32; 4] {
    let (w, h) = (r.min(1.0), (1.0 / r).min(1.0));
    [(1.0 - w) / 2.0, (1.0 - h) / 2.0, (1.0 + w) / 2.0, (1.0 + h) / 2.0]
}

/// Mueve (`asa` = 0,0) o estira la selección `s` = [x0, y0, x1, y1] desde un borde o esquina
/// (-1 izquierda/arriba, 1 derecha/abajo), sin salir de la foto. `r` fija ancho/alto.
pub fn ajustar_recorte(s: [f32; 4], asa: (i8, i8), d: (f32, f32), r: Option<f32>) -> [f32; 4] {
    const MIN: f32 = 0.04;
    let [mut x0, mut y0, mut x1, mut y1] = s;
    if asa == (0, 0) {
        let (dx, dy) = (d.0.clamp(-x0, (1.0 - x1).max(-x0)), d.1.clamp(-y0, (1.0 - y1).max(-y0)));
        return [x0 + dx, y0 + dy, x1 + dx, y1 + dy];
    }
    match asa.0 {
        -1 => x0 = (x0 + d.0).min(x1 - MIN).max(0.0),
        1 => x1 = (x1 + d.0).max(x0 + MIN).min(1.0),
        _ => {}
    }
    match asa.1 {
        -1 => y0 = (y0 + d.1).min(y1 - MIN).max(0.0),
        1 => y1 = (y1 + d.1).max(y0 + MIN).min(1.0),
        _ => {}
    }
    let Some(r) = r else { return [x0, y0, x1, y1] };
    // El lado opuesto no se mueve; en un borde, el otro eje se reparte alrededor del centro.
    let (cx, cy) = ((s[0] + s[2]) / 2.0, (s[1] + s[3]) / 2.0);
    let hueco = |lado: i8, a: f32, b: f32, c: f32| match lado {
        -1 => b,
        1 => 1.0 - a,
        _ => 2.0 * c.min(1.0 - c),
    };
    let (max_w, max_h) = (hueco(asa.0, s[0], s[2], cx), hueco(asa.1, s[1], s[3], cy));
    let pedido = match asa {
        (_, 0) => x1 - x0,
        (0, _) => (y1 - y0) * r,
        _ => (x1 - x0).max((y1 - y0) * r),
    };
    let w = pedido.min(max_w).min(max_h * r);
    let h = w / r;
    let tramo = |lado: i8, a: f32, b: f32, c: f32, largo: f32| match lado {
        -1 => (b - largo, b),
        1 => (a, a + largo),
        _ => (c - largo / 2.0, c + largo / 2.0),
    };
    let ((x0, x1), (y0, y1)) = (tramo(asa.0, s[0], s[2], cx, w), tramo(asa.1, s[1], s[3], cy, h));
    [x0, y0, x1, y1]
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

/// Cuánto dura el deslizamiento del zoom, en segundos.
pub const DURA_ZOOM: f32 = 0.31;
/// Lo que acerca una muesca de la rueda: ×1,1.
pub const PASO_RUEDA: f32 = 0.1375;

/// Punto entre `a` y `b` a los `t` segundos de empezar, frenando al llegar.
/// Duración, curva y paso salen de grabar el zoom de Fotos de Windows.
pub fn deslizar(a: f32, b: f32, t: f32) -> f32 {
    let p = 1.0 - (t / DURA_ZOOM).clamp(0.0, 1.0);
    b + (a - b) * p * p
}

/// Escala a la que se ve la foto sin zoom: cabe entera y, si es más pequeña que el hueco, no se estira.
pub fn encaje(foto: (f32, f32), hueco: (f32, f32), estirar: bool) -> f32 {
    let e = (hueco.0 / foto.0).min(hueco.1 / foto.1);
    if estirar { e } else { e.min(1.0) }
}

/// No deja arrastrar la foto más allá de sus bordes; si cabe entera en un eje, va centrada.
pub fn limitar(d: (f32, f32), foto: (f32, f32), hueco: (f32, f32)) -> (f32, f32) {
    let f = |d: f32, foto: f32, hueco: f32| {
        let tope = ((foto - hueco) / 2.0).max(0.0);
        d.clamp(-tope, tope)
    };
    (f(d.0, foto.0, hueco.0), f(d.1, foto.1, hueco.1))
}

/// Desplazamiento nuevo al escalar por `k` sin que se mueva lo que hay bajo `ancla` (desde el centro).
pub fn anclar(d: (f32, f32), ancla: (f32, f32), k: f32) -> (f32, f32) {
    (ancla.0 + (d.0 - ancla.0) * k, ancla.1 + (d.1 - ancla.1) * k)
}

/// Parte recorrida del desplazamiento cuando el zoom va por `z`, de `z0` a `z1`: la misma que
/// del tamaño, para que lo que está bajo el cursor no se mueva. Sin cambio de tamaño, `tiempo`.
pub fn avance(z0: f32, z1: f32, z: f32, tiempo: f32) -> f32 {
    let (a, b) = (2f32.powf(z0), 2f32.powf(z1));
    if (b - a).abs() < 1e-4 { tiempo } else { (2f32.powf(z) - a) / (b - a) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn la_foto_no_se_descoloca() {
        use super::{anclar, encaje, limitar};
        assert_eq!(limitar((500.0, -500.0), (100.0, 100.0), (800.0, 600.0)), (0.0, 0.0));
        assert_eq!(limitar((500.0, -500.0), (1000.0, 700.0), (800.0, 600.0)), (100.0, -50.0));
        // Lo que está bajo el cursor sigue ahí: (a - d) / escala no cambia.
        assert_eq!(anclar((10.0, 0.0), (50.0, 20.0), 2.0), (-30.0, -20.0));
        assert_eq!(encaje((120.0, 90.0), (800.0, 600.0), false), 1.0);
        assert_eq!(encaje((1600.0, 600.0), (800.0, 600.0), false), 0.5);
    }

    #[test]
    fn el_zoom_se_desliza_y_llega_justo() {
        use super::{DURA_ZOOM, deslizar};
        assert_eq!(deslizar(1.0, 2.0, 0.0), 1.0);
        assert_eq!(deslizar(1.0, 2.0, DURA_ZOOM), 2.0);
        assert_eq!(deslizar(1.0, 2.0, 9.0), 2.0);
        assert_eq!(deslizar(1.0, 2.0, DURA_ZOOM / 2.0), 1.75);
    }

    #[test]
    fn lo_que_hay_bajo_el_cursor_no_se_mueve_mientras_se_acerca() {
        use super::{anclar, avance};
        let (ancla, z1) = ((100.0, 200.0), 1.4f32);
        let fin = anclar((0.0, 0.0), ancla, 2f32.powf(z1));
        for z in [0.2, 0.7, 1.1] {
            let (u, k) = (avance(0.0, z1, z, 0.5), 2f32.powf(z));
            let punto = fin.1 * u + ancla.1 * k;
            assert!((punto - ancla.1).abs() < 0.01, "{punto}");
        }
        assert_eq!(avance(1.0, 1.0, 1.0, 0.5), 0.5);
    }

    #[test]
    fn renombrar_no_pisa_y_conserva_la_extension() {
        use super::{renombrado, renombrar};
        let dir = std::env::temp_dir().join(format!("rustyviewer-nombre-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.jpg"), dir.join("b.jpg"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert_eq!(renombrado(&a, " c d "), Some(dir.join("c d.jpg")));
        assert!(["", "  ", "x/y", r"..\x", "x:y", "x?"].iter().all(|n| renombrado(&a, n).is_none()));
        assert!(renombrar(&a, &b).is_err());
        assert_eq!(std::fs::read(&b).unwrap(), b"b");
        renombrar(&a, &dir.join("A.jpg")).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn el_campo_de_texto_edita() {
        let mut c = super::Campo::new("foto");
        c.escribir('a');
        c.escribir('ñ');
        c.mover(0);
        c.suprimir();
        c.escribir('b');
        c.mover(99);
        c.retroceso();
        assert_eq!((c.texto().as_str(), c.cursor), ("b", 1));
        let mut d = super::Campo::new("x");
        d.retroceso();
        d.retroceso();
        assert_eq!(d.texto(), "");
    }

    #[test]
    fn giro_velocidad_y_volumen() {
        use super::{leer_volumen, orientacion, otra_velocidad};
        assert_eq!([0.0, 90.0, 180.0, 270.0].map(|g| orientacion(g, false)), [1, 6, 3, 8]);
        // Lo que se escribe es lo que se vuelve a leer.
        for o in 1..=8 {
            let (g, e) = super::de_orientacion(o);
            assert_eq!(orientacion(g, e), o as u16);
        }
        assert_eq!(super::componer((90.0, true), 90.0, false), (0.0, true));
        assert_eq!(super::en_original(0.0, 0.0, 90.0, false), (0.0, 1.0));
        assert_eq!(super::en_original(0.0, 0.0, 0.0, true), (1.0, 0.0));
        assert_eq!((otra_velocidad(1.0), otra_velocidad(2.0), otra_velocidad(0.5)), (1.25, 0.5, 1.0));
        assert_eq!((leer_volumen("0.5 1"), leer_volumen("7 0"), leer_volumen("x")), (Some((0.5, true)), None, None));
    }

    #[test]
    fn las_flechas_dan_la_vuelta() {
        use super::vecino;
        assert_eq!((vecino(0, -1, 3), vecino(2, 1, 3), vecino(1, 1, 3)), (Some(2), Some(0), Some(2)));
        assert_eq!((vecino(0, 1, 1), vecino(0, 1, 0)), (None, None));
    }

    #[test]
    fn guarda_y_borra_una_marca() {
        let dir = std::env::temp_dir().join(format!("rustyviewer-marca-{}", std::process::id()));
        let marca = dir.join("fullscreen");
        super::recordar(&marca, true);
        assert!(marca.exists());
        super::recordar(&marca, false);
        assert!(!marca.exists());
        let _ = std::fs::remove_dir(dir);
    }


    #[test]
    fn el_dib_va_de_abajo_arriba_y_sobre_blanco() {
        // 1×2: arriba rojo opaco, abajo transparente.
        let d = super::dib(1, 2, &[0, 0, 255, 255, 0, 0, 0, 0]);
        assert_eq!((d.len(), d[4], d[8], d[14]), (48, 1, 2, 32));
        assert_eq!(d[40..48], [255, 255, 255, 255, 0, 0, 255, 255]);
    }
    #[test]
    fn el_exe_declara_la_version_del_paquete() {
        let rc = include_str!("../assets/app.rc");
        assert!(rc.contains(concat!("\"FileVersion\", \"", env!("CARGO_PKG_VERSION"), "\"")));
    }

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
    fn recorte_en_pixeles_y_nombre_de_la_copia() {
        assert_eq!(en_pixeles([0.75, 1.5, 0.25, 0.5], 800, 600), (200, 300, 400, 300));
        assert_eq!(en_pixeles([1.0, 0.0, 1.0, 0.0], 800, 600), (799, 0, 1, 1));
        assert_eq!(destino_recorte(Path::new("no-existe/a.webp"), "crop"), Path::new("no-existe/a (crop).png"));
        assert_eq!(destino_recorte(Path::new("no-existe/a.JPG"), "crop"), Path::new("no-existe/a (crop).jpg"));
    }

    #[test]
    fn marco_del_recorte() {
        let todo = [0.0, 0.0, 1.0, 1.0];
        assert_eq!(ajustar_recorte(todo, (-1, -1), (0.25, 0.5), None), [0.25, 0.5, 1.0, 1.0]);
        assert_eq!(ajustar_recorte([0.25, 0.25, 0.75, 0.75], (0, 0), (9.0, -9.0), None), [0.5, 0.0, 1.0, 0.5]);
        assert_eq!(recorte_centrado(0.5), [0.25, 0.0, 0.75, 1.0]);
        // Con proporción fija sigue dentro de la foto y conserva la forma.
        assert_eq!(ajustar_recorte(todo, (1, 1), (-0.5, -0.75), Some(1.0)), [0.0, 0.0, 0.5, 0.5]);
        assert_eq!(ajustar_recorte([0.25, 0.0, 0.75, 0.5], (1, 0), (0.25, 0.0), Some(1.0)), [0.25, 0.0, 0.75, 0.5]);
    }

    #[test]
    fn orden_formatos_reloj_y_colores() {
        let mut v = vec![PathBuf::from("f10.png"), PathBuf::from("F2.png")];
        ordenar(&mut v);
        assert_eq!(v[0], PathBuf::from("F2.png"));
        assert!(es_video(Path::new("a.MKV")) && !es_video(Path::new("a.ts")) && !es_video(Path::new("a.mp3")));
        for ext in ["MP3", "wav", "FLAC", "m4a", "aac", "ogg", "opus", "WMA"] {
            assert!(es_audio(Path::new(&format!("a.{ext}"))));
        }
        assert!(!es_audio(Path::new("a.mp4")));
        let dir = std::env::temp_dir().join(format!("rustyviewer-listar-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["b.mp3", "a.png", "c.txt"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let (_, archivos) = listar(&dir, Orden::Nombre);
        assert_eq!(archivos, vec![dir.join("a.png"), dir.join("b.mp3")]);
        let _ = std::fs::remove_dir_all(dir);
        assert_eq!((INGLES.artista, ESPANOL.artista, COREANO.artista), ("Artist", "Artista", "아티스트"));
        assert_eq!((reloj(75.0), reloj(3661.0), reloj(f64::NAN)), ("01:15".into(), "1:01:01".into(), "00:00".into()));
        let a = Aspecto::de_json(r##"{"version":1,"theme":"light","colors":{"content":"#00000000","window":"#FFFFFF66","text":"#000000"}}"##).unwrap();
        assert_eq!((a.fondo, a.texto), ([1.0; 3], [0.0; 3]));
        assert!(Aspecto::de_json("{\"version\":1,").is_none());
    }
}
