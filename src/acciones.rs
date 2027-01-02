//! Órdenes del menú de clic derecho que se piden a Windows.
//! Todas se llaman sin el estado prestado: sus ventanas atienden mensajes.

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::UI::Shell::PropertiesSystem::{GPS_DEFAULT, GPS_READWRITE, PDFF_DEFAULT, PSFormatForDisplayAlloc, IPropertyStore, PSGetPropertyKeyFromName, SHGetPropertyStoreFromParsingName};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegSetKeyValueW};
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{Error, w};
use crate::{files, media};
use std::cell::RefCell;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::TypedEventHandler;
use windows::Storage::{IStorageItem, StorageFile};
use windows::Win32::Foundation::{E_BOUNDS, HANDLE, HWND, POINT};
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, Interface, PCWSTR, Result, factory};
use windows_collections::{IIterable, IIterable_Impl, IIterator, IIterator_Impl};
use windows_core::implement;

const CF_DIB: u32 = 8;
const CF_HDROP: u32 = 15;

thread_local!(static COMPARTIDO: RefCell<Option<(DataTransferManager, i64)>> = const { RefCell::new(None) });

/// `StorageFile` se puede usar desde cualquier hilo (es un objeto ágil de WinRT),
/// pero la biblioteca no lo declara.
struct Agil(StorageFile);
// SAFETY: ver arriba.
unsafe impl Send for Agil {}
// SAFETY: ídem.
unsafe impl Sync for Agil {}

impl Agil {
    // Por método y no por campo: así los cierres capturan el envoltorio entero.
    fn copia(&self) -> Agil {
        Agil(self.0.clone())
    }
}

/// Lista de un solo archivo: las que trae la biblioteca no admiten objetos de Windows.
#[implement(IIterable<IStorageItem>)]
struct Uno(Agil);

impl IIterable_Impl<IStorageItem> for Uno_Impl {
    fn First(&self) -> Result<IIterator<IStorageItem>> {
        Ok(Recorrido(self.0.copia(), AtomicBool::new(false)).into())
    }
}

#[implement(IIterator<IStorageItem>)]
struct Recorrido(Agil, AtomicBool);

impl IIterator_Impl<IStorageItem> for Recorrido_Impl {
    fn Current(&self) -> Result<IStorageItem> {
        if self.1.load(Ordering::Relaxed) { Err(E_BOUNDS.into()) } else { self.0.0.cast() }
    }

    fn HasCurrent(&self) -> Result<bool> {
        Ok(!self.1.load(Ordering::Relaxed))
    }

    fn MoveNext(&self) -> Result<bool> {
        self.1.store(true, Ordering::Relaxed);
        Ok(false)
    }

    fn GetMany(&self, destino: &mut [Option<IStorageItem>]) -> Result<u32> {
        let Some(hueco) = destino.first_mut() else { return Ok(0) };
        if self.1.swap(true, Ordering::Relaxed) {
            return Ok(0);
        }
        *hueco = Some(self.0.0.cast()?);
        Ok(1)
    }
}

/// El panel "Compartir" de Windows, con sus aplicaciones.
pub fn compartir(h: HWND, ruta: &Path) -> Result<()> {
    let archivo = Agil(StorageFile::GetFileFromPathAsync(&HSTRING::from(ruta))?.join()?);
    let titulo = HSTRING::from(files::nombre(ruta));
    let interop: IDataTransferManagerInterop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    // SAFETY: la ventana es la propia.
    let gestor: DataTransferManager = unsafe { interop.GetForWindow(h)? };
    COMPARTIDO.with_borrow_mut(|anterior| -> Result<()> {
        if let Some((g, ficha)) = anterior.take() {
            let _ = g.RemoveDataRequested(ficha);
        }
        let ficha = gestor.DataRequested(&TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(move |_, pedido| {
            if let Some(pedido) = pedido.as_ref() {
                let datos = pedido.Request()?.Data()?;
                datos.Properties()?.SetTitle(&titulo)?;
                datos.SetStorageItems(&IIterable::<IStorageItem>::from(Uno(archivo.copia())), true)?;
            }
            Ok(())
        }))?;
        *anterior = Some((gestor.clone(), ficha));
        Ok(())
    })?;
    // SAFETY: ídem.
    unsafe { interop.ShowShareUIForWindow(h) }
}

/// El archivo (para pegarlo en una carpeta) y, si es una foto, también su imagen.
pub fn copiar_archivo(h: HWND, ruta: &Path, imagen: Option<(f32, bool)>) -> Result<()> {
    // Lista de archivos: cabecera DROPFILES de 20 bytes (fWide = 1) y rutas acabadas en doble nulo.
    let mut lista = vec![0u8; 20];
    lista[0] = 20;
    lista[16] = 1;
    lista.extend(ruta.as_os_str().encode_wide().chain([0, 0]).flat_map(u16::to_le_bytes));
    let dib = imagen.and_then(|(giro, espejo)| media::pixeles_girados(ruta, giro, espejo).ok()).map(|(w, h, p)| files::dib(w, h, &p));
    // SAFETY: cada bloque tiene el tamaño de sus datos; si el portapapeles lo acepta, pasa a ser suyo.
    unsafe {
        OpenClipboard(Some(h))?;
        let hecho = EmptyClipboard().and_then(|()| {
            for (formato, datos) in [(CF_HDROP, Some(&lista)), (CF_DIB, dib.as_ref())] {
                let Some(datos) = datos else { continue };
                let bloque = GlobalAlloc(GMEM_MOVEABLE, datos.len())?;
                let p = GlobalLock(bloque).cast::<u8>();
                if !p.is_null() {
                    std::ptr::copy_nonoverlapping(datos.as_ptr(), p, datos.len());
                    let _ = GlobalUnlock(bloque);
                    SetClipboardData(formato, Some(HANDLE(bloque.0)))?;
                }
            }
            Ok(())
        });
        let _ = CloseClipboard();
        hecho
    }
}

/// El asistente de impresión de Windows.
pub fn imprimir(h: HWND, ruta: &Path) -> Result<()> {
    // SAFETY: la ruta vive durante la llamada.
    let abierto = unsafe { ShellExecuteW(Some(h), w!("print"), &HSTRING::from(ruta), None, None, SW_SHOWNORMAL) };
    if abierto.0 as isize > 32 { Ok(()) } else { Err(Error::empty()) }
}

/// Cámara, fecha de la toma y exposición, ya en el formato de Windows. Vacío lo que no conste.
pub fn toma(ruta: &Path) -> [String; 3] {
    propiedades(ruta, [w!("System.Photo.CameraModel"), w!("System.Photo.DateTaken")], &[
        w!("System.Photo.FNumber"),
        w!("System.Photo.ExposureTime"),
        w!("System.Photo.ISOSpeed"),
        w!("System.Photo.FocalLength"),
    ])
}

/// Título, intérprete y álbum que Windows lee de un archivo de sonido (sirve de respaldo para WMA y otros).
pub fn audio_windows(ruta: &Path) -> [String; 3] {
    propiedades(ruta, [w!("System.Title"), w!("System.Music.Artist")], &[w!("System.Music.AlbumTitle")])
}

fn propiedades(ruta: &Path, fijas: [PCWSTR; 2], ultima: &[PCWSTR]) -> [String; 3] {
    // SAFETY: objetos COM locales; las cadenas que devuelve Windows se liberan tras copiarlas.
    unsafe {
        let Ok(datos) = SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(&HSTRING::from(ruta), None, GPS_DEFAULT) else { return Default::default() };
        let leer = |nombre: PCWSTR| -> String {
            let mut clave = PROPERTYKEY::default();
            if PSGetPropertyKeyFromName(nombre, &mut clave).is_err() {
                return String::new();
            }
            let Ok(valor) = datos.GetValue(&clave) else { return String::new() };
            let Ok(p) = PSFormatForDisplayAlloc(&clave, &valor, PDFF_DEFAULT) else { return String::new() };
            let texto = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0.cast()));
            texto.replace(['\u{200E}', '\u{200F}'], "")
        };
        let tercera = ultima.iter().map(|&k| leer(k)).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        [leer(fijas[0]), leer(fijas[1]), tercera]
    }
}

/// El diálogo "Abrir con" de Windows.
pub fn abrir_con(h: HWND, ruta: &Path) {
    let ruta = HSTRING::from(ruta);
    let datos = OPENASINFO { pcszFile: PCWSTR(ruta.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC };
    // SAFETY: `ruta` vive durante la llamada. Cancelar devuelve error y no hay nada que avisar.
    unsafe {
        let _ = SHOpenWithDialog(Some(h), &datos);
    }
}

pub fn fondo_de_pantalla(ruta: &Path) -> Result<()> {
    // SAFETY: objeto COM local; sin monitor concreto se pone en todos.
    unsafe {
        let escritorio: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        escritorio.SetWallpaper(PCWSTR::null(), &HSTRING::from(ruta))
    }
}

/// Dónde dibujar un menú de `ancho` × `alto` abierto en `p` sin salirse de la ventana.
/// Lo que hay que apuntar en HKCU para que Windows ofrezca el visor: lo mismo que `registrar.ps1`.
fn registro(exe: &str) -> Vec<(String, String, String)> {
    const ID: &str = "rustyviewer.media";
    let clases = r"Software\Classes";
    let app = format!(r"{clases}\Applications\rustyviewer.exe");
    let capacidades = r"Software\rustyviewer\Capabilities";
    let orden = format!("\"{exe}\" \"%1\"");
    let mut v = Vec::new();
    let mut poner = |clave: String, nombre: &str, valor: &str| v.push((clave, nombre.to_string(), valor.to_string()));
    poner(format!(r"{clases}\{ID}"), "", "Photo or video (rustyviewer)");
    poner(format!(r"{clases}\{ID}\shell\open\command"), "", &orden);
    poner(app.clone(), "FriendlyAppName", "rustyviewer");
    poner(format!(r"{app}\shell\open\command"), "", &orden);
    poner(capacidades.into(), "ApplicationName", "rustyviewer");
    poner(capacidades.into(), "ApplicationDescription", "Photo and video viewer");
    for e in crate::files::IMAGENES.iter().chain(crate::files::VIDEOS).chain(crate::files::AUDIOS) {
        let e = format!(".{e}");
        poner(format!(r"{clases}\{e}\OpenWithProgids"), ID, "");
        poner(format!(r"{app}\SupportedTypes"), &e, "");
        poner(format!(r"{capacidades}\FileAssociations"), &e, ID);
    }
    poner(r"Software\RegisteredApplications".into(), "rustyviewer", capacidades);
    v
}

/// Lo de `registro` que es solo nuestro (se borra entero) y, en claves compartidas, solo nuestro valor.
const CLAVES_PROPIAS: [&str; 3] = [r"Software\Classes\rustyviewer.media", r"Software\Classes\Applications\rustyviewer.exe", r"Software\rustyviewer"];

fn valores_en_claves_ajenas() -> Vec<(String, String)> {
    registro("").into_iter().filter(|(c, ..)| !CLAVES_PROPIAS.iter().any(|p| c.starts_with(p))).map(|(c, n, _)| (c, n)).collect()
}

/// `--uninstall`: deshace lo que el programa puso fuera de su carpeta. Repetirlo no hace nada.
pub fn desinstalar() {
    // SAFETY: cadenas propias; borrar algo que no existe solo devuelve un error.
    unsafe {
        for clave in CLAVES_PROPIAS {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(clave));
        }
        for (clave, nombre) in valores_en_claves_ajenas() {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(clave), &HSTRING::from(nombre));
        }
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    for marca in ["welcomed", "fullscreen", "volume", "enlarge", "order"].into_iter().filter_map(crate::files::marca) {
        let _ = std::fs::remove_file(&marca);
        // Solo se quita la carpeta si quedó vacía.
        let _ = marca.parent().map(std::fs::remove_dir);
    }
}

/// Registra el visor y abre la página de Windows donde se elige: un programa no puede ponerse solo.
pub fn predeterminado(h: HWND) -> Result<()> {
    let exe = std::env::current_exe().map_err(|_| Error::empty())?;
    for (clave, nombre, valor) in registro(&exe.to_string_lossy()) {
        let datos: Vec<u16> = valor.encode_utf16().chain([0]).collect();
        // SAFETY: cadenas propias, vivas durante la llamada; el tamaño va en bytes.
        unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(clave), &HSTRING::from(nombre), REG_SZ.0, Some(datos.as_ptr().cast()), (datos.len() * 2) as u32).ok()?;
        }
    }
    // SAFETY: aviso al Explorador y apertura de Configuración.
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        let abierto = ShellExecuteW(Some(h), w!("open"), w!("ms-settings:defaultapps?registeredAppUser=rustyviewer"), None, None, SW_SHOWNORMAL);
        if abierto.0 as isize <= 32 {
            return Err(Error::empty());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn desinstalar_no_toca_nada_ajeno() {
        let ajenos = super::valores_en_claves_ajenas();
        assert!(!ajenos.is_empty());
        // En una clave compartida solo se borra el valor con nuestro nombre.
        assert!(ajenos.iter().all(|(c, n)| n.starts_with("rustyviewer") && (c.ends_with("OpenWithProgids") || c.ends_with("RegisteredApplications"))));
    }

    #[test]
    fn el_registro_cubre_todos_los_formatos() {
        let v = super::registro(r"C:\x y\v.exe");
        assert!(v.iter().any(|(c, _, d)| c.ends_with(r"shell\open\command") && d == r#""C:\x y\v.exe" "%1""#));
        for e in crate::files::IMAGENES.iter().chain(crate::files::VIDEOS).chain(crate::files::AUDIOS) {
            assert!(v.iter().any(|(c, n, _)| c.ends_with("FileAssociations") && *n == format!(".{e}")));
        }
    }
}

/// Apunta el giro en la propia foto sin volver a comprimirla (JPG y TIFF): conserva calidad y datos.
pub fn guardar_orientacion(ruta: &Path, orientacion: u16) -> Result<()> {
    // SAFETY: almacén de propiedades local; se cierra al soltarlo.
    unsafe {
        let almacen: IPropertyStore = SHGetPropertyStoreFromParsingName(&HSTRING::from(ruta), None, GPS_READWRITE)?;
        let mut clave = PROPERTYKEY::default();
        PSGetPropertyKeyFromName(w!("System.Photo.Orientation"), &mut clave)?;
        almacen.SetValue(&clave, &PROPVARIANT::from(orientacion))?;
        almacen.Commit()
    }
}

pub fn colocar(p: POINT, ancho: f32, alto: f32, ventana: (f32, f32)) -> (f32, f32) {
    let f = |p: f32, lado: f32, total: f32| if p + lado > total { (p - lado).max(0.0) } else { p };
    (f(p.x as f32, ancho, ventana.0), f(p.y as f32, alto, ventana.1))
}
