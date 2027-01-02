//! Lectores y cuentas de las funciones que no hacen falta para arrancar: portapapeles, papelera…

use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

fn u32_en(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// Un DIB del portapapeles como archivo BMP: basta con ponerle la cabecera delante.
pub fn bmp_de_dib(dib: &[u8]) -> Option<Vec<u8>> {
    let cabecera = u32_en(dib, 0).filter(|&c| c >= 40)?;
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let colores = match u32_en(dib, 32)? {
        0 if bits <= 8 => 1 << bits,
        n => n,
    };
    let mascaras = if u32_en(dib, 16)? == 3 && cabecera == 40 { 12 } else { 0 };
    let total = u32::try_from(14 + dib.len()).ok()?;
    let datos = colores.checked_mul(4)?.checked_add(14 + mascaras)?.checked_add(cabecera).filter(|&d| d <= total)?;
    let mut v = Vec::with_capacity(total as usize);
    v.extend(b"BM");
    v.extend(total.to_le_bytes());
    v.extend([0; 4]);
    v.extend(datos.to_le_bytes());
    v.extend(dib);
    Some(v)
}

/// Texto de un archivo de subtítulos: UTF-8, UTF-16 con marca o, si no, el de Windows occidental.
fn texto_de(b: &[u8]) -> String {
    if let Some(resto) = b.strip_prefix(&[0xFF, 0xFE]) {
        let letras: Vec<u16> = resto.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&letras);
    }
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    // shortcut: sin UTF-8 se lee como Latin-1; otras páginas de códigos (coreano, cirílico) saldrían mal.
    std::str::from_utf8(b).map_or_else(|_| b.iter().map(|&c| c as char).collect(), str::to_string)
}

/// "00:01:02,500" (SRT) o "01:02.500" (VTT), en segundos.
fn instante(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").split(':').try_fold(0.0, |t, p| Some(t * 60.0 + p.parse::<f64>().ok()?))
}

/// Un subtítulo: desde cuándo, hasta cuándo y qué dice.
pub type Subtitulo = (f64, f64, String);

/// Lee SRT o VTT. Las etiquetas de estilo se quitan.
pub fn subtitulos(bytes: &[u8]) -> Vec<Subtitulo> {
    let texto = texto_de(bytes).replace('\r', "");
    let mut todos = Vec::new();
    for bloque in texto.split("\n\n") {
        let mut lineas = bloque.lines().skip_while(|l| !l.contains("-->"));
        let Some((de, a)) = lineas.next().and_then(|l| l.split_once("-->")) else { continue };
        let (Some(de), Some(a)) = (instante(de), a.split_whitespace().next().and_then(instante)) else { continue };
        let mut dice = String::new();
        let mut etiqueta = false;
        for c in lineas.collect::<Vec<_>>().join("\n").chars() {
            match c {
                '<' | '{' => etiqueta = true,
                '>' | '}' if etiqueta => etiqueta = false,
                _ if !etiqueta => dice.push(c),
                _ => {}
            }
        }
        if !dice.trim().is_empty() {
            todos.push((de, a, dice.trim().to_string()));
        }
    }
    todos
}

/// Los subtítulos o letras que acompañan a un video o audio: mismo nombre, `.srt`, `.vtt` o `.lrc`.
pub fn subtitulos_de(medio: &Path) -> Vec<Subtitulo> {
    if let Some(b) = ["srt", "vtt"].iter().find_map(|e| std::fs::read(medio.with_extension(e)).ok()) {
        return subtitulos(&b);
    }
    std::fs::read(medio.with_extension("lrc")).ok().map(|b| letras_lrc(&b)).unwrap_or_default()
}

/// Letras sincronizadas LRC: `[mm:ss.xx] verso`. Una línea vacía corta la anterior.
pub fn letras_lrc(bytes: &[u8]) -> Vec<Subtitulo> {
    let mut marcas = Vec::new();
    for linea in texto_de(bytes).lines() {
        let mut resto = linea.trim();
        let mut tiempos = Vec::new();
        while let Some(dentro) = resto.strip_prefix('[').and_then(|r| r.split_once(']')) {
            let Some((m, s)) = dentro.0.split_once(':') else { break };
            let (Ok(m), Ok(s)) = (m.trim().parse::<u32>(), s.trim().replace(',', ".").parse::<f64>()) else { break };
            if !(0.0..60.0).contains(&s) {
                break;
            }
            tiempos.push(m as f64 * 60.0 + s);
            resto = dentro.1;
        }
        let dicho = resto.trim();
        for t in tiempos {
            marcas.push((t, dicho.to_string()));
        }
    }
    marcas.sort_by(|a, b| a.0.total_cmp(&b.0));
    marcas
        .iter()
        .enumerate()
        .filter(|(_, (_, d))| !d.is_empty())
        .filter_map(|(i, (de, d))| {
            let a = marcas.get(i + 1).map_or(de + 6.0, |m| m.0);
            (a > *de).then(|| (*de, a, d.clone()))
        })
        .collect()
}

/// Metadatos y carátula incrustada de un archivo de audio (ID3v2 o ID3v1).
#[derive(Default, Debug, PartialEq)]
pub struct DatosAudio {
    pub titulo: String,
    pub artista: String,
    pub album: String,
    pub caratula: Option<Vec<u8>>,
}

fn sin_sinc(b: &[u8]) -> Option<usize> {
    let &[a, b, c, d] = b else { return None };
    ((a | b | c | d) < 128).then(|| ((a as usize) << 21) | ((b as usize) << 14) | ((c as usize) << 7) | d as usize)
}

fn quitar_sinc(b: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        v.push(b[i]);
        i += if b[i] == 0xFF && b.get(i + 1) == Some(&0) { 2 } else { 1 };
    }
    v
}

fn texto_id3(datos: &[u8]) -> String {
    let Some((&cod, r)) = datos.split_first() else { return String::new() };
    let bruto = match cod {
        0 => r.iter().map(|&c| c as char).collect::<String>(),
        1 => {
            let (le, r) = match r {
                [0xFE, 0xFF, resto @ ..] => (false, resto),
                [0xFF, 0xFE, resto @ ..] => (true, resto),
                _ => (true, r),
            };
            let u: Vec<u16> = r.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
            String::from_utf16_lossy(&u)
        }
        2 => {
            let u: Vec<u16> = r.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&u)
        }
        3 => String::from_utf8_lossy(r).into_owned(),
        _ => return String::new(),
    };
    bruto.split('\0').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
}

fn imagen_id3(datos: &[u8], v22: bool) -> Option<(u8, Vec<u8>)> {
    let (&cod, mut r) = datos.split_first()?;
    if v22 {
        if r.get(..3)? == b"-->" {
            return None;
        }
        r = r.get(3..)?;
    } else {
        let fin = r.iter().position(|&b| b == 0)?;
        if &r[..fin] == b"-->" {
            return None;
        }
        r = r.get(fin + 1..)?;
    }
    let (&tipo, r) = r.split_first()?;
    let img = if matches!(cod, 1 | 2) {
        let fin = r.chunks_exact(2).position(|c| c == [0, 0])?;
        r.get((fin + 1) * 2..)?
    } else {
        let fin = r.iter().position(|&b| b == 0)?;
        r.get(fin + 1..)?
    };
    (!img.is_empty()).then(|| (tipo, img.to_vec()))
}

/// Lee las etiquetas ID3v2 de `cabecera` (lo que empieza por `"ID3"`).
pub fn id3v2(cabecera: &[u8]) -> Option<DatosAudio> {
    let cab = cabecera.get(..10)?;
    if &cab[..3] != b"ID3" || !matches!(cab[3], 2..=4) {
        return None;
    }
    let (ver, marcas, largo) = (cab[3], cab[5], sin_sinc(&cab[6..10])?);
    let crudo = cabecera.get(10..10 + largo.min(cabecera.len() - 10))?;
    let desinc;
    let mut cuerpo = if ver < 4 && marcas & 0x80 != 0 {
        desinc = quitar_sinc(crudo);
        desinc.as_slice()
    } else {
        crudo
    };
    if marcas & 0x40 != 0 {
        let salto = if ver == 4 { sin_sinc(cuerpo.get(..4)?)? } else { 4usize.checked_add(be(cuerpo, 0, 4)?)? };
        cuerpo = cuerpo.get(salto..)?;
    }
    let mut out = DatosAudio::default();
    let mut mejor_tipo = u8::MAX;
    let mut i = 0;
    while cuerpo.get(i).is_some_and(|&b| b != 0) {
        let (id, tam, f1, cabeza) = if ver == 2 {
            let Some(tam) = be(cuerpo, i + 3, 3) else { break };
            (cuerpo.get(i..i + 3)?, tam, 0u8, 6usize)
        } else {
            let Some(h) = cuerpo.get(i..i + 10) else { break };
            let tam = if ver == 4 { sin_sinc(&h[4..8]).or_else(|| be(h, 4, 4)) } else { be(h, 4, 4) };
            let Some(tam) = tam else { break };
            (&h[..4], tam, h[9], 10usize)
        };
        let Some(mut marco) = cuerpo.get(i + cabeza..i.checked_add(cabeza)?.checked_add(tam)?) else { break };
        i += cabeza + tam;
        if (ver == 3 && f1 & 0xC0 != 0) || (ver == 4 && f1 & 0x0C != 0) {
            continue;
        }
        let extra = usize::from((ver == 3 && f1 & 0x20 != 0) || (ver == 4 && f1 & 0x40 != 0))
            + if ver == 4 && f1 & 0x01 != 0 { 4 } else { 0 };
        let Some(resto) = marco.get(extra..) else { continue };
        marco = resto;
        let propio;
        if ver == 4 && (marcas & 0x80 != 0 || f1 & 0x02 != 0) {
            propio = quitar_sinc(marco);
            marco = &propio;
        }
        match id {
            b"TIT2" | b"TT2" if out.titulo.is_empty() => out.titulo = texto_id3(marco),
            b"TPE1" | b"TP1" if out.artista.is_empty() => out.artista = texto_id3(marco),
            b"TALB" | b"TAL" if out.album.is_empty() => out.album = texto_id3(marco),
            b"APIC" | b"PIC" if mejor_tipo != 3 => {
                if let Some((tipo, img)) = imagen_id3(marco, ver == 2)
                    && (out.caratula.is_none() || tipo == 3)
                {
                    mejor_tipo = tipo;
                    out.caratula = Some(img);
                }
            }
            _ => {}
        }
    }
    Some(out)
}

/// Lee solo las etiquetas ID3 del principio (y, si faltan, los 128 bytes finales de ID3v1), sin cargar el audio entero.
pub fn datos_audio(ruta: &Path) -> DatosAudio {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(ruta) else { return DatosAudio::default() };
    let mut cab = [0u8; 10];
    let mut out = if f.read_exact(&mut cab).is_ok() && &cab[..3] == b"ID3" && let Some(largo) = sin_sinc(&cab[6..10]) {
        let tope = largo.min(16 << 20);
        let mut todo = Vec::with_capacity(10 + tope);
        todo.extend_from_slice(&cab);
        let _ = (&mut f).take(tope as u64).read_to_end(&mut todo);
        id3v2(&todo).unwrap_or_default()
    } else {
        DatosAudio::default()
    };
    if out.titulo.is_empty() && out.artista.is_empty() && out.album.is_empty() {
        let mut cola = [0u8; 128];
        if f.seek(SeekFrom::End(-128)).is_ok() && f.read_exact(&mut cola).is_ok() && &cola[..3] == b"TAG" {
            let campo = |r: &[u8]| texto_de(r).trim_matches(['\0', ' ']).trim().to_string();
            out.titulo = campo(&cola[3..33]);
            out.artista = campo(&cola[33..63]);
            out.album = campo(&cola[63..93]);
        }
    }
    out
}

/// Ancho y alto que declara un SVG: `width`/`height` en puntos o, si faltan, su `viewBox`.
pub fn medidas_svg(svg: &str) -> Option<(f32, f32)> {
    let inicio = svg.find("<svg")?;
    let raiz = &svg[inicio..inicio + svg[inicio..].find('>')?];
    let atributo = |nombre: &str| {
        raiz.match_indices(nombre).filter(|&(i, _)| raiz[..i].ends_with(char::is_whitespace)).find_map(|(i, _)| {
            let resto = raiz[i + nombre.len()..].trim_start().strip_prefix('=')?.trim_start();
            let comilla = resto.chars().next().filter(|&c| c == '"' || c == '\'')?;
            resto[1..].split(comilla).next()
        })
    };
    let numero = |n: &str| atributo(n).and_then(|v| v.trim().trim_end_matches("px").parse::<f32>().ok()).filter(|&v| v > 0.0);
    numero("width").zip(numero("height")).or_else(|| {
        let v: Vec<f32> = atributo("viewBox")?.split([' ', ',']).filter_map(|p| p.parse().ok()).collect();
        (v.len() == 4 && v[2] > 0.0 && v[3] > 0.0).then(|| (v[2], v[3]))
    })
}

fn be(b: &[u8], i: usize, n: usize) -> Option<usize> {
    b.get(i..i.checked_add(n)?)?.iter().try_fold(0usize, |t, &x| t.checked_mul(256)?.checked_add(x as usize))
}

/// Ancho y alto de un PSD o PSB, con solo su cabecera.
pub fn medidas_psd(d: &[u8]) -> Option<(u32, u32)> {
    d.starts_with(b"8BPS").then_some(())?;
    Some((be(d, 18, 4)? as u32, be(d, 14, 4)? as u32))
}

/// La imagen ya compuesta que Photoshop guarda al final del archivo, en BGRA.
// shortcut: RGB, gris y CMYK de 8 o 16 bits, sin transparencia; otros modos no se abren.
pub fn psd(d: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let (ancho, alto) = medidas_psd(d)?;
    let (version, canales, bits, modo) = (be(d, 4, 2)?, be(d, 12, 2)?, be(d, 22, 2)?, be(d, 24, 2)?);
    let usados = match modo {
        1 => 1,
        3 => 3,
        4 => 4,
        _ => return None,
    };
    if !matches!(version, 1 | 2) || !matches!(bits, 8 | 16) || canales < usados || ancho == 0 || alto == 0 || ancho.max(alto) > 16384 {
        return None;
    }
    let (w, h) = (ancho as usize, alto as usize);
    // Datos de color, recursos y capas: se saltan.
    let mut i = 26usize;
    for largo in [4, 4, if version == 2 { 8 } else { 4 }] {
        i = i.checked_add(largo)?.checked_add(be(d, i, largo)?)?;
    }
    let compresion = be(d, i, 2)?;
    i += 2;
    let fila = w * bits / 8;
    let cuenta = if version == 2 { 4 } else { 2 };
    let mut tabla = i;
    if compresion == 1 {
        i = i.checked_add(canales.checked_mul(h)?.checked_mul(cuenta)?)?;
    } else if compresion != 0 {
        return None;
    }
    let mut salida = vec![255u8; w * h * 4];
    let mut linea = vec![0u8; fila];
    for canal in 0..usados {
        for y in 0..h {
            if compresion == 0 {
                linea.copy_from_slice(d.get(i..i.checked_add(fila)?)?);
                i += fila;
            } else {
                // PackBits: repeticiones y tramos literales.
                let largo = be(d, tabla, cuenta)?;
                tabla += cuenta;
                let mut datos = d.get(i..i.checked_add(largo)?)?.iter().copied();
                i += largo;
                let mut x = 0;
                while x < fila {
                    let n = datos.next()? as i8;
                    if n >= 0 {
                        for _ in 0..=n {
                            *linea.get_mut(x)? = datos.next()?;
                            x += 1;
                        }
                    } else if n != -128 {
                        let v = datos.next()?;
                        let fin = x + 1 - n as isize as usize;
                        let fin = fin.min(fila);
                        linea.get_mut(x..fin)?.fill(v);
                        x = fin;
                    }
                }
            }
            // De 16 bits basta el byte alto.
            for x in 0..w {
                let v = linea[x * bits / 8];
                let p = &mut salida[(y * w + x) * 4..][..4];
                match (modo, canal) {
                    (1, _) => p[..3].fill(v),
                    (3, c) => p[2 - c] = v,
                    // CMYK va invertido: 255 es sin tinta.
                    (_, 3) => p[..3].iter_mut().for_each(|c| *c = (*c as u16 * v as u16 / 255) as u8),
                    (_, c) => p[2 - c] = v,
                }
            }
        }
    }
    Some((ancho, alto, salida))
}

/// Ruta original apuntada en un `$I` de la papelera (formato de Windows 10 en adelante).
fn original_de_papelera(i: &[u8]) -> Option<PathBuf> {
    if u32_en(i, 0)? != 2 {
        return None;
    }
    let largo = u32_en(i, 24)? as usize;
    let texto = i.get(28..28usize.checked_add(largo.checked_mul(2)?)?)?;
    let letras: Vec<u16> = texto.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    Some(PathBuf::from(String::from_utf16(&letras).ok()?))
}

/// Saca de la papelera lo último que se borró de `original`. Nunca pisa un archivo.
pub fn restaurar(original: &Path) -> bool {
    let Some(raiz) = original.ancestors().last() else { return false };
    let buscado = original.to_string_lossy().to_lowercase();
    let reciente = std::fs::read_dir(raiz.join("$Recycle.Bin"))
        .into_iter()
        .flatten()
        .flatten()
        // Las papeleras de otros usuarios no se pueden leer.
        .filter_map(|u| std::fs::read_dir(u.path()).ok())
        .flat_map(|d| d.flatten())
        .filter(|e| e.file_name().to_string_lossy().starts_with("$I"))
        .filter(|e| {
            std::fs::read(e.path()).ok().and_then(|b| original_de_papelera(&b)).is_some_and(|p| p.to_string_lossy().to_lowercase() == buscado)
        })
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
    let Some(apunte) = reciente else { return false };
    let contenido = apunte.path().with_file_name(apunte.file_name().to_string_lossy().replacen("$I", "$R", 1));
    let hecho = !original.exists() && std::fs::rename(contenido, original).is_ok();
    if hecho {
        let _ = std::fs::remove_file(apunte.path());
    }
    hecho
}

/// Lo que hay en el portapapeles, como archivo que abrir: el que se copió o, si es una imagen
/// suelta (una captura), un BMP temporal. Escribirlo así no cuesta comprimir nada.
pub fn pegar(h: HWND) -> Option<PathBuf> {
    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;
    // SAFETY: el portapapeles se cierra siempre; el bloque se copia mientras está fijado.
    let dib = unsafe {
        OpenClipboard(Some(h)).ok()?;
        let archivo = GetClipboardData(CF_HDROP).ok().and_then(|d| {
            let mut nombre = vec![0u16; 32768];
            let n = DragQueryFileW(HDROP(d.0), 0, Some(&mut nombre)) as usize;
            (n > 0).then(|| PathBuf::from(String::from_utf16_lossy(&nombre[..n])))
        });
        let dib = archivo.is_none().then(|| {
            let bloque = HGLOBAL(GetClipboardData(CF_DIB).ok()?.0);
            let p = GlobalLock(bloque).cast::<u8>();
            if p.is_null() {
                return None;
            }
            let copia = std::slice::from_raw_parts(p, GlobalSize(bloque)).to_vec();
            let _ = GlobalUnlock(bloque);
            Some(copia)
        });
        let _ = CloseClipboard();
        if archivo.is_some() {
            return archivo;
        }
        dib.flatten()?
    };
    let bmp = bmp_de_dib(&dib)?;
    let carpeta = std::env::temp_dir().join("rustyviewer-pegado");
    std::fs::create_dir_all(&carpeta).ok()?;
    // Solo queda la última pegada.
    for viejo in std::fs::read_dir(&carpeta).ok()?.flatten() {
        let _ = std::fs::remove_file(viejo.path());
    }
    let momento = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let ruta = carpeta.join(format!("pegado-{momento}.bmp"));
    std::fs::write(&ruta, bmp).ok()?;
    Some(ruta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_dib_gana_su_cabecera() {
        let mut dib = [40u32, 2, 1, 1 | 32 << 16, 0, 8, 0, 0, 0, 0].map(u32::to_le_bytes).concat();
        dib.extend([0; 8]);
        let bmp = bmp_de_dib(&dib).unwrap();
        assert_eq!((&bmp[..2], u32_en(&bmp, 10), bmp.len()), (&b"BM"[..], Some(54), 62));
        assert!(bmp_de_dib(&dib[..20]).is_none());
    }

    #[test]
    fn la_papelera_dice_de_donde_venia() {
        let mut i = 2u64.to_le_bytes().to_vec();
        i.extend([0; 16]);
        i.extend(8u32.to_le_bytes());
        i.extend("C:\\a.jpg".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(original_de_papelera(&i), Some(PathBuf::from("C:\\a.jpg")));
        assert_eq!(original_de_papelera(&i[..30]), None);
    }

    #[test]
    fn srt_y_vtt_dan_tiempos_y_texto_sin_etiquetas() {
        let srt = b"1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>Hola</i>\r\nadi\xF3s\r\n\r\n2\r\nmal --> 1\r\nx\r\n";
        assert_eq!(subtitulos(srt), vec![(1.5, 3.0, "Hola\nadi\u{f3}s".to_string())]);
        assert_eq!(subtitulos(b"WEBVTT\n\n01:02.000 --> 01:04.000 align:start\nHi")[0].0, 62.0);
    }

    #[test]
    fn el_svg_dice_su_tamano() {
        assert_eq!(medidas_svg("<?xml?><svg width=\"24px\" height='12'>"), Some((24.0, 12.0)));
        assert_eq!(medidas_svg("<svg stroke-width=\"2\" width=\"100%\" viewBox=\"0 0 48 32\">"), Some((48.0, 32.0)));
        assert_eq!(medidas_svg("<svg>"), None);
    }

    #[test]
    fn un_psd_comprimido_se_lee_y_uno_cortado_no() {
        let mut d = b"8BPS\x00\x01\0\0\0\0\0\0\x00\x03\0\0\0\x01\0\0\0\x02\x00\x08\x00\x03".to_vec();
        d.extend([0; 12]);
        d.extend([0, 1, 0, 2, 0, 2, 0, 2]);
        d.extend([0xFF, 10, 0xFF, 20, 0xFF, 30]);
        assert_eq!(psd(&d), Some((2, 1, vec![30, 20, 10, 255, 30, 20, 10, 255])));
        assert_eq!(psd(&d[..d.len() - 1]), None);
    }

    #[test]
    fn lrc_da_tiempos_ordenados_y_corta_en_blanco() {
        let lrc = b"[ar:Alguien]\n[00:10.00][00:30,50] Estribillo\n[00:15.00]\n[00:20.00] Verso\n";
        assert_eq!(
            letras_lrc(lrc),
            vec![
                (10.0, 15.0, "Estribillo".into()),
                (20.0, 30.5, "Verso".into()),
                (30.5, 36.5, "Estribillo".into()),
            ]
        );
    }

    #[test]
    fn id3_lee_texto_y_caratula_y_aguanta_cortes() {
        let marco = |id: &[u8; 4], cuerpo: &[u8]| {
            let mut v = id.to_vec();
            v.extend((cuerpo.len() as u32).to_be_bytes());
            v.extend([0, 0]);
            v.extend_from_slice(cuerpo);
            v
        };
        let mut cuerpos = Vec::new();
        // UTF-8 (3), UTF-16 con BOM (1) y Latin-1 (0).
        cuerpos.extend(marco(b"TIT2", b"\x03Canci\xC3\xB3n\0"));
        let mut utf16 = vec![1, 0xFF, 0xFE];
        utf16.extend("Intérprete".encode_utf16().flat_map(u16::to_le_bytes));
        cuerpos.extend(marco(b"TPE1", &utf16));
        cuerpos.extend(marco(b"TALB", b"\x00Disco\0"));
        // Dos imágenes: gana la portada (tipo 3) frente a otra anterior (tipo 0).
        cuerpos.extend(marco(b"APIC", b"\x00image/png\0\x00otra\0AAA"));
        cuerpos.extend(marco(b"APIC", b"\x03image/jpeg\0\x03portada\0\xFF\xD8\xFF\xD9"));
        let n = cuerpos.len();
        let sinc = [((n >> 21) & 127) as u8, ((n >> 14) & 127) as u8, ((n >> 7) & 127) as u8, (n & 127) as u8];
        let mut tag = b"ID3\x03\x00\x00".to_vec();
        tag.extend(sinc);
        tag.extend(cuerpos);
        let leido = id3v2(&tag).unwrap();
        assert_eq!((leido.titulo.as_str(), leido.artista.as_str(), leido.album.as_str()), ("Canción", "Intérprete", "Disco"));
        assert_eq!(leido.caratula.as_deref(), Some(&b"\xFF\xD8\xFF\xD9"[..]));
        // Cortado por cualquier byte, nunca revienta.
        for k in 0..tag.len() {
            let _ = id3v2(&tag[..k]);
        }
        // Si no hay ID3v2, cae a los 128 bytes de ID3v1 al final del MP3.
        let ruta = std::env::temp_dir().join(format!("rustyviewer-id3v1-{}.mp3", std::process::id()));
        let mut mp3 = vec![0xFF, 0xFB, 0x90, 0x64];
        mp3.resize(417, 0);
        let mut v1 = [0u8; 128];
        v1[..3].copy_from_slice(b"TAG");
        v1[3..8].copy_from_slice(b"Pista");
        v1[33..38].copy_from_slice(b"Autor");
        v1[63..68].copy_from_slice(b"Obra ");
        mp3.extend(v1);
        std::fs::write(&ruta, &mp3).unwrap();
        let d = datos_audio(&ruta);
        assert_eq!((d.titulo.as_str(), d.artista.as_str(), d.album.as_str(), d.caratula), ("Pista", "Autor", "Obra", None));
        let _ = std::fs::remove_file(ruta);
    }
}
