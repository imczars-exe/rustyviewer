//! "Guardar como": otro formato, otro tamaño, una foto o la carpeta entera.

use crate::media;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SetWindowTextW};
use windows::core::{HSTRING, Interface, w};

/// Fin de un lote: `wparam` son las convertidas y `lparam` las que fallaron.
pub const WM_LOTE: u32 = 0x8006;

/// Opciones de tamaño del diálogo, en su orden. La primera, sin cambiarlo.
const TAMANOS: [&str; 7] = ["100 %", "75 %", "50 %", "25 %", "3840 px", "1920 px", "1280 px"];

/// Medidas al elegir la opción `n`. Nunca agranda.
pub fn medidas_destino(ancho: u32, alto: u32, n: u32) -> (u32, u32) {
    let e = match n {
        1 => 0.75,
        2 => 0.5,
        3 => 0.25,
        4..=6 => [3840.0, 1920.0, 1280.0][n as usize - 4] / ancho.max(alto).max(1) as f64,
        _ => 1.0,
    };
    let f = |v: u32| ((v as f64 * e.min(1.0)).round() as u32).max(1);
    (f(ancho), f(alto))
}

/// "nombre.ext" en `carpeta`, numerado si ya existe: un lote nunca pisa nada.
pub fn libre(carpeta: &Path, origen: &Path, ext: &str) -> PathBuf {
    let base = origen.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    (1..)
        .map(|n| carpeta.join(if n == 1 { format!("{base}.{ext}") } else { format!("{base} ({n}).{ext}") }))
        .find(|p| !p.exists())
        .unwrap_or_default()
}

pub struct Eleccion {
    pub destino: PathBuf,
    pub tamano: u32,
    pub carpeta: bool,
}

/// El "Guardar como" de Windows con el tamaño y "toda la carpeta". `None` si se cancela.
pub unsafe fn preguntar(h: HWND, origen: &Path, etiqueta_tamano: &str, etiqueta_carpeta: &str) -> Option<Eleccion> {
    let tipos = [
        COMDLG_FILTERSPEC { pszName: w!("JPEG"), pszSpec: w!("*.jpg;*.jpeg") },
        COMDLG_FILTERSPEC { pszName: w!("PNG"), pszSpec: w!("*.png") },
        COMDLG_FILTERSPEC { pszName: w!("WebP"), pszSpec: w!("*.webp") },
        COMDLG_FILTERSPEC { pszName: w!("BMP"), pszSpec: w!("*.bmp") },
        COMDLG_FILTERSPEC { pszName: w!("TIFF"), pszSpec: w!("*.tif;*.tiff") },
    ];
    let propuesto = libre(origen.parent()?, origen, "jpg");
    // SAFETY: objetos COM locales; la ruta devuelta se libera tras copiarla.
    unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetFileTypes(&tipos).ok()?;
        d.SetDefaultExtension(w!("jpg")).ok()?;
        d.SetFileName(&HSTRING::from(crate::files::nombre(&propuesto))).ok()?;
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(origen.parent()?), None) {
            let _ = d.SetFolder(&item);
        }
        let mas: IFileDialogCustomize = d.cast().ok()?;
        mas.StartVisualGroup(1, &HSTRING::from(etiqueta_tamano)).ok()?;
        mas.AddComboBox(2).ok()?;
        for (i, t) in TAMANOS.iter().enumerate() {
            mas.AddControlItem(2, i as u32, &HSTRING::from(*t)).ok()?;
        }
        mas.SetSelectedControlItem(2, 0).ok()?;
        mas.EndVisualGroup().ok()?;
        mas.AddCheckButton(3, &HSTRING::from(etiqueta_carpeta), false).ok()?;
        d.Show(Some(h)).ok()?;
        let ruta = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let texto = ruta.to_string();
        CoTaskMemFree(Some(ruta.0 as *const _));
        Some(Eleccion {
            destino: PathBuf::from(texto.ok()?),
            tamano: mas.GetSelectedControlItem(2).ok()?,
            carpeta: mas.GetCheckButtonState(3).ok()?.as_bool(),
        })
    }
}

/// Convierte todas las fotos en otro hilo, con la cuenta en el título.
pub fn lote(h: HWND, fotos: Vec<PathBuf>, carpeta: PathBuf, ext: String, tamano: u32) {
    let h = h.0 as isize;
    std::thread::spawn(move || {
        let h = HWND(h as *mut _);
        // SAFETY: WIC necesita COM en este hilo.
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        let (mut bien, mut mal) = (0usize, 0isize);
        for (i, foto) in fotos.iter().enumerate() {
            // SAFETY: cambiar el título desde otro hilo solo envía un mensaje.
            unsafe { _ = SetWindowTextW(h, &HSTRING::from(format!("rustyviewer - {}/{}", i + 1, fotos.len()))) };
            match media::convertir(foto, &libre(&carpeta, foto, &ext), None, tamano) {
                Ok(()) => bien += 1,
                Err(_) => mal += 1,
            }
        }
        // SAFETY: PostMessage es seguro desde cualquier hilo.
        unsafe { _ = PostMessageW(Some(h), WM_LOTE, WPARAM(bien), LPARAM(mal)) };
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn reducir_guarda_la_forma_y_nunca_agranda() {
        use super::medidas_destino;
        assert_eq!(medidas_destino(4000, 3000, 0), (4000, 3000));
        assert_eq!(medidas_destino(4000, 3000, 2), (2000, 1500));
        assert_eq!(medidas_destino(4000, 3000, 5), (1920, 1440));
        assert_eq!(medidas_destino(800, 600, 4), (800, 600));
    }
}
