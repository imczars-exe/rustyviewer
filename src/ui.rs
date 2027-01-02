//! La interfaz: barra superior con ruta, lista lateral, barra de video y de estado.

use crate::files::{self, extension, es_video, nombre, reloj};
use crate::gfx::{Alinear, Gfx, ICONOS, rect};
use crate::{App, Contenido};
use std::path::PathBuf;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

const LISTA: char = '\u{E700}';
const CARPETA: char = '\u{E8B7}';
const ANTERIOR: char = '\u{E76B}';
const SIGUIENTE: char = '\u{E76C}';
const ATRAS: char = '\u{E72B}';
const ADELANTE: char = '\u{E72A}';
const PLAY: char = '\u{E768}';
const PAUSA: char = '\u{E769}';
const VOLUMEN: char = '\u{E767}';
const MUDO: char = '\u{E74F}';
const COMPLETA: char = '\u{E740}';
const VENTANA: char = '\u{E73F}';
const GIRAR: char = '\u{E7AD}';
const ACERCAR: char = '\u{E8A3}';
const ALEJAR: char = '\u{E71F}';
const AJUSTAR: char = '\u{E9A6}';
const FOTO: char = '\u{EB9F}';
const VIDEO: char = '\u{E714}';
const AUDIO: char = '\u{E8D6}';
const MINIMIZAR: char = '\u{E921}';
const MAXIMIZAR: char = '\u{E922}';
const RESTAURAR: char = '\u{E923}';
const CERRAR: char = '\u{E8BB}';
const INFO: char = '\u{E946}';
const REPETIR: char = '\u{E8EE}';
const NOMBRE: char = '\u{E8AC}';
const GUARDAR_GIRO: char = '\u{E74E}';
const PRESENTAR: char = '\u{E786}';
const RECORTAR: char = '\u{E7A8}';
const COMPARTIR: char = '\u{E72D}';
const COPIAR: char = '\u{E8C8}';
const RUTA: char = '\u{E71B}';
const ABRIR_CON: char = '\u{E7AC}';
const AJUSTES: char = '\u{E713}';
const MARCADO: char = '\u{E73A}';
const SIN_MARCAR: char = '\u{E739}';
const ELIMINAR: char = '\u{E74D}';
const TECLADO: char = '\u{E92E}';
const VOLTEAR: char = '\u{E8AB}';
const GOTA: char = '\u{EF3C}';
const DOS: char = '\u{E89A}';
const IMPRIMIR: char = '\u{E749}';
const ORDEN: char = '\u{E8CB}';

/// Órdenes del menú de clic derecho.
#[derive(Clone, Copy)]
pub enum Opcion {
    Compartir,
    Copiar,
    CopiarRuta,
    AbrirCon,
    Ubicacion,
    Girar,
    Recortar,
    Fondo,
    Eliminar,
    Predeterminado,
    Ampliar,
    Renombrar,
    GuardarGiro,
    Presentacion,
    Imprimir,
    Orden,
    Atajos,
    GuardarCuadro,
    GuardarComo,
    Voltear,
    Cuentagotas,
    Comparar,
}

#[derive(Clone)]
pub enum Zona {
    Lista,
    Anterior,
    Siguiente,
    Atras,
    Adelante,
    Minimizar,
    Maximizar,
    Cerrar,
    Alejar,
    Acercar,
    Ajustar,
    Girar,
    Completa,
    Info,
    Copiar,
    Ubicacion,
    Recortar,
    Guardar,
    Cancelar,
    /// Arrastre del marco del recorte: (0, 0) lo mueve; si no, el borde o esquina que se estira.
    Seleccion(i8, i8),
    Proporciones,
    Proporcion(usize),
    Menu(Opcion),
    Elegir,
    AhoraNo,
    Pausa,
    Repetir,
    Velocidad,
    Silencio,
    Volumen,
    Tiempo,
    Abrir(PathBuf),
    Carpeta(Option<PathBuf>),
    /// El rótulo de la comparación: pulsarlo la cierra.
    Comparando,
    /// El panel de atajos: un clic en cualquier sitio lo cierra.
    CerrarAtajos,
    /// Fondo de un panel: se traga los clics.
    Nada,
}

/// Contexto de un fotograma: dibuja y apunta las zonas pulsables.
struct Lienzo<'a> {
    g: &'a mut Gfx,
    app: &'a mut App,
}

fn dentro(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

impl Lienzo<'_> {
    fn px(&self, v: f32) -> f32 {
        (v * self.app.escala).round()
    }

    fn zona(&mut self, r: D2D_RECT_F, z: Zona) -> bool {
        let (x, y) = self.app.raton;
        self.app.zonas.push((r, z));
        dentro(&r, x, y)
    }

    fn texto(&mut self, s: &str, medida: f32, r: D2D_RECT_F, c: files::Rgb, al: Alinear) {
        let medida = medida * self.app.escala * self.app.aspecto.escala_texto;
        self.g.texto(s, &self.app.aspecto.letra, medida, r, c, al);
    }

    fn icono(&mut self, cx: f32, cy: f32, ch: char, medida: f32, c: files::Rgb) {
        let h = self.px(16.0);
        let medida = medida * self.app.escala;
        self.g.texto(&ch.to_string(), ICONOS, medida, rect(cx - h, cy - h, cx + h, cy + h), c, Alinear::Centro);
    }

    fn boton(&mut self, cx: f32, cy: f32, ch: char, z: Zona, c: files::Rgb) {
        let h = self.px(16.0);
        let r = rect(cx - h, cy - h, cx + h, cy + h);
        if self.zona(r, z) {
            self.g.caja(r, self.px(6.0), self.app.aspecto.elegido);
        }
        self.icono(cx, cy, ch, 15.0, c);
    }

    fn panel(&mut self, r: D2D_RECT_F, radio: f32) {
        self.g.caja(r, radio, self.app.aspecto.barra);
        self.g.contorno(r, radio, self.app.aspecto.borde, 1.0);
    }

    /// Lo que cambia cómo se ve (barra de abajo).
    fn de_vista(&self) -> Vec<(char, Zona)> {
        let completa = if self.app.completa { VENTANA } else { COMPLETA };
        if self.app.es_audio() {
            return vec![(completa, Zona::Completa)];
        }
        vec![(ALEJAR, Zona::Alejar), (ACERCAR, Zona::Acercar), (AJUSTAR, Zona::Ajustar), (completa, Zona::Completa)]
    }

    /// Lo que actúa sobre el archivo (barra de arriba).
    fn de_archivo(&self) -> Vec<(char, Zona)> {
        if self.app.es_audio() {
            return Vec::new();
        }
        let mut v = vec![(GIRAR, Zona::Girar)];
        if self.app.puede_recortar() {
            v.push((RECORTAR, Zona::Recortar));
        }
        v
    }

    /// El nombre del icono bajo el ratón, cuando lleva un momento quieto.
    fn pista(&mut self, ancho: f32, alto: f32) {
        if self.app.arrastre.is_some() || self.app.movido.elapsed().as_secs_f32() < 0.4 {
            return;
        }
        let (x, y) = self.app.raton;
        let Some((r, z)) = self.app.zonas.iter().rev().find(|(r, _)| dentro(r, x, y)).cloned() else { return };
        let t = self.app.textos();
        let nombre = match z {
            Zona::Lista => t.archivos,
            Zona::Atras => t.atras,
            Zona::Adelante => t.adelante,
            Zona::Anterior => t.anterior,
            Zona::Siguiente => t.siguiente,
            Zona::Alejar => t.alejar,
            Zona::Acercar => t.acercar,
            Zona::Ajustar => t.ajustar,
            Zona::Completa => t.completa,
            Zona::Girar => t.girar,
            Zona::Recortar => t.recortar,
            Zona::Info => t.info,
            Zona::Pausa => t.pausa,
            Zona::Silencio => t.silencio,
            Zona::Repetir => t.repetir,
            _ => return,
        };
        let medida = 12.0 * self.app.escala * self.app.aspecto.escala_texto;
        let w = self.g.ancho_texto(nombre, &self.app.aspecto.letra, medida) + self.px(18.0);
        let h = self.px(26.0);
        let x0 = ((r.left + r.right - w) / 2.0).min(ancho - w - self.px(4.0)).max(self.px(4.0));
        let y0 = if r.bottom + h + self.px(6.0) < alto { r.bottom + self.px(6.0) } else { r.top - h - self.px(6.0) };
        let caja = rect(x0, y0, x0 + w, y0 + h);
        self.panel(caja, self.px(6.0));
        let color = self.app.aspecto.texto;
        self.texto(nombre, 12.0, caja, color, Alinear::Centro);
    }

    /// Velo fuera de la selección, marco con tiradores y, al arrastrar, cuadrícula y medidas.
    fn seleccion(&mut self) {
        let Some(s) = self.app.seleccion.filter(|_| self.app.recortando) else { return };
        let v = self.app.vista;
        let (w, h) = (v.right - v.left, v.bottom - v.top);
        let r = rect(v.left + s[0] * w, v.top + s[1] * h, v.left + s[2] * w, v.top + s[3] * h);
        let (negro, blanco) = ([0.0; 3], [1.0; 3]);
        for fuera in [
            rect(v.left, v.top, v.right, r.top),
            rect(v.left, r.bottom, v.right, v.bottom),
            rect(v.left, r.top, r.left, r.bottom),
            rect(r.right, r.top, v.right, r.bottom),
        ] {
            self.g.velo(fuera, negro, 0.6);
        }
        self.g.contorno(r, 0.0, blanco, 1.0);
        let arrastrando = matches!(self.app.arrastre, Some(Zona::Seleccion(..)));
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        if arrastrando {
            for i in [1.0, 2.0] {
                let (x, y) = (r.left + (r.right - r.left) * i / 3.0, r.top + (r.bottom - r.top) * i / 3.0);
                self.g.velo(rect(x, r.top, x + 1.0, r.bottom), blanco, 0.5);
                self.g.velo(rect(r.left, y, r.right, y + 1.0), blanco, 0.5);
            }
        }
        // Dentro se mueve; los tiradores (apuntados después, ganan) estiran.
        self.zona(r, Zona::Seleccion(0, 0));
        let (g, largo, toque) = (self.px(2.0), self.px(20.0).min((r.right - r.left) / 3.0).min((r.bottom - r.top) / 3.0), self.px(12.0));
        for (hx, hy) in [(0i8, -1i8), (0, 1), (-1, 0), (1, 0), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
            let x = [r.left, cx, r.right][(hx + 1) as usize];
            let y = [r.top, cy, r.bottom][(hy + 1) as usize];
            // Un trazo por cada borde que toca: las esquinas quedan en L.
            let mut trazos = Vec::new();
            if hy != 0 {
                let (a, b) = match hx { -1 => (x - g, x + largo), 1 => (x - largo, x + g), _ => (x - largo / 2.0, x + largo / 2.0) };
                trazos.push(rect(a, y - g, b, y + g));
            }
            if hx != 0 {
                let (a, b) = match hy { -1 => (y - g, y + largo), 1 => (y - largo, y + g), _ => (y - largo / 2.0, y + largo / 2.0) };
                trazos.push(rect(x - g, a, x + g, b));
            }
            for t in &trazos {
                self.g.velo(rect(t.left - 1.0, t.top - 1.0, t.right + 1.0, t.bottom + 1.0), negro, 0.35);
            }
            for t in &trazos {
                self.g.caja(*t, g, blanco);
            }
            let zona = match (hx, hy) {
                (0, _) => rect(r.left + toque, y - toque, r.right - toque, y + toque),
                (_, 0) => rect(x - toque, r.top + toque, x + toque, r.bottom - toque),
                _ => rect(x - toque, y - toque, x + toque, y + toque),
            };
            self.zona(zona, Zona::Seleccion(hx, hy));
        }
        if arrastrando {
            let (vw, vh) = self.app.medidas_vistas();
            let (_, _, pw, ph) = files::en_pixeles(s, vw, vh);
            self.etiqueta(&format!("{pw} x {ph}"), cx, r.bottom - self.px(24.0));
            let (a, b) = self.app.proporcion_elegida().unwrap_or_else(|| files::reducida(pw, ph));
            if a.max(b) <= 21 {
                self.etiqueta(&format!("{a} : {b}"), cx, r.top + self.px(24.0));
            }
        }
    }

    fn etiqueta(&mut self, s: &str, cx: f32, cy: f32) {
        let medida = 13.0 * self.app.escala * self.app.aspecto.escala_texto;
        let w = self.g.ancho_texto(s, &self.app.aspecto.letra, medida) / 2.0 + self.px(8.0);
        let r = rect(cx - w, cy - self.px(13.0), cx + w, cy + self.px(13.0));
        self.g.velo(r, [0.0; 3], 0.75);
        self.texto(s, 13.0, r, [1.0; 3], Alinear::Centro);
    }

    fn nombre_proporcion(&self, i: usize) -> String {
        let t = self.app.textos();
        match i {
            0 => t.libre.into(),
            1 => t.original.into(),
            2 => t.cuadrado.into(),
            _ => files::PROPORCIONES.get(i - 3).map(|(a, b)| format!("{a}:{b}")).unwrap_or_default(),
        }
    }

    /// Botones del recorte, centrados en la altura `y`, fuera de la foto.
    fn barra_recorte(&mut self, medio: f32, y: f32) {
        let a = self.app.aspecto.clone();
        let t = self.app.textos();
        let caja = rect(medio - self.px(210.0), y - self.px(24.0), medio + self.px(210.0), y + self.px(24.0));
        self.panel(caja, self.px(12.0));
        self.zona(caja, Zona::Nada);
        let mut x = caja.left + self.px(8.0);
        let proporcion = format!("{}  ▾", self.nombre_proporcion(self.app.proporcion));
        let botones = [
            (proporcion.as_str(), Zona::Proporciones, 148.0, a.borde),
            (t.guardar, Zona::Guardar, 140.0, a.acento),
            (t.cancelar, Zona::Cancelar, 100.0, a.borde),
        ];
        for (s, z, ancho, marco) in botones {
            let b = rect(x, y - self.px(16.0), x + self.px(ancho), y + self.px(16.0));
            if self.zona(b, z) {
                self.g.caja(b, self.px(8.0), a.elegido);
            }
            self.g.contorno(b, self.px(8.0), marco, 1.0);
            self.texto(s, 13.0, b, a.texto, Alinear::Centro);
            x = b.right + self.px(8.0);
        }
    }

    /// Rejilla de proporciones, sobre la barra (o debajo en pantalla completa).
    fn menu_proporciones(&mut self) {
        let Some((barra, _)) = self.app.zonas.iter().find(|(_, z)| matches!(z, Zona::Proporciones)).cloned() else { return };
        let a = self.app.aspecto.clone();
        let (cw, ch, m) = (self.px(76.0), self.px(60.0), self.px(8.0));
        let (w, h) = (cw * 4.0 + m * 2.0, ch * 4.0 + m * 2.0);
        let y0 = if barra.top - h - m * 2.0 > 0.0 { barra.top - h - m * 1.5 } else { barra.bottom + m * 1.5 };
        let caja = rect(barra.left - m, y0, barra.left - m + w, y0 + h);
        self.panel(caja, self.px(12.0));
        self.zona(caja, Zona::Nada);
        let (vw, vh) = self.app.medidas_vistas();
        for i in 0..3 + files::PROPORCIONES.len() {
            let (x, y) = (caja.left + m + (i % 4) as f32 * cw, caja.top + m + (i / 4) as f32 * ch);
            let celda = rect(x + 2.0, y + 2.0, x + cw - 2.0, y + ch - 2.0);
            if self.zona(celda, Zona::Proporcion(i)) {
                self.g.caja(celda, self.px(8.0), a.elegido);
            }
            if i == self.app.proporcion {
                self.g.contorno(celda, self.px(8.0), a.acento, 1.5);
            }
            // Dibujito con la forma de la proporción.
            let forma = match i {
                0 => 1.3,
                1 => vw as f32 / vh.max(1) as f32,
                2 => 1.0,
                _ => files::PROPORCIONES[i - 3].0 as f32 / files::PROPORCIONES[i - 3].1 as f32,
            };
            let lado = self.px(20.0);
            let (fw, fh) = (lado * forma.min(1.0), lado / forma.max(1.0));
            let (cx, cy) = (x + cw / 2.0, y + self.px(21.0));
            self.g.contorno(rect(cx - fw / 2.0, cy - fh / 2.0, cx + fw / 2.0, cy + fh / 2.0), self.px(2.0), a.texto, 1.0);
            let nombre = self.nombre_proporcion(i);
            self.texto(&nombre, 11.0, rect(x, y + self.px(36.0), x + cw, y + ch - 2.0), a.texto, Alinear::Centro);
        }
    }

    /// Anterior y siguiente, a los lados de la foto.
    fn flechas(&mut self, area: D2D_RECT_F) {
        if self.app.posicion().is_none() || self.app.explorando.is_some() || self.app.archivos.len() < 2 {
            return;
        }
        let a = self.app.aspecto.clone();
        let (y, k, sep) = ((area.top + area.bottom) / 2.0, self.px(20.0), self.px(30.0));
        let lados = [
            (area.left + sep, ANTERIOR, Zona::Anterior),
            (area.right - sep, SIGUIENTE, Zona::Siguiente),
        ];
        for (x, ch, z) in lados {
            let r = rect(x - k, y - k, x + k, y + k);
            self.panel(r, k);
            if self.zona(r, z) {
                self.g.caja(r, k, a.elegido);
            }
            self.icono(x, y, ch, 14.0, a.texto);
        }
    }

    fn superior(&mut self, ancho: f32, alto: f32) {
        let y = alto / 2.0;
        let (texto, acento) = (self.app.aspecto.texto, self.app.aspecto.acento);
        self.boton(self.px(24.0), y, LISTA, Zona::Lista, if self.app.paneles { acento } else { texto });
        let tenue = self.app.aspecto.borde;
        let (atras, adelante) = (self.app.historial.puede(-1), self.app.historial.puede(1));
        self.boton(self.px(64.0), y, ATRAS, Zona::Atras, if atras { texto } else { tenue });
        self.boton(self.px(100.0), y, ADELANTE, Zona::Adelante, if adelante { texto } else { tenue });
        self.botones_ventana(ancho, alto);
        let mut derecha = ancho - self.px(46.0) * 3.0 - self.px(28.0);
        let raya = derecha + self.px(22.0);
        self.g.caja(rect(raya, self.px(14.0), raya + 1.0, alto - self.px(14.0)), 0.0, self.app.aspecto.borde);
        self.boton(derecha, y, INFO, Zona::Info, if self.app.info { acento } else { texto });
        derecha -= self.px(36.0);
        for (ch, z) in self.de_archivo().into_iter().rev() {
            self.boton(derecha, y, ch, z, texto);
            derecha -= self.px(36.0);
        }
        let (x0, x1) = (self.px(128.0), derecha - self.px(4.0));
        if x1 - x0 >= self.px(120.0) {
            self.panel(rect(x0, y - self.px(17.0), x1, y + self.px(17.0)), self.px(17.0));
            self.ruta(x0, x1, y);
        }
    }

    /// Ruta como la del Explorador: cada carpeta se puede pulsar.
    fn ruta(&mut self, x0: f32, x1: f32, y: f32) {
        let (tenue, texto) = (self.app.aspecto.tenue, self.app.aspecto.texto);
        let Some(dir) = self.app.carpeta_visible() else {
            let h = self.px(14.0);
            self.texto("rustyviewer", 14.0, rect(x0 + self.px(16.0), y - h, x1, y + h), tenue, Alinear::Izquierda);
            return;
        };
        let mut migas: Vec<(String, Zona)> =
            dir.ancestors().map(|p| (nombre(p), Zona::Carpeta(Some(p.to_path_buf())))).collect();
        migas.reverse();
        let carpetas = migas.len();
        if self.app.explorando.is_none()
            && let Some(a) = &self.app.archivo
        {
            migas.push((nombre(a), Zona::Carpeta(None)));
        }
        let (margen, sep) = (self.px(7.0), self.px(16.0));
        let medida = 14.0 * self.app.escala * self.app.aspecto.escala_texto;
        let anchos: Vec<f32> =
            migas.iter().map(|m| self.g.ancho_texto(&m.0, &self.app.aspecto.letra, medida) + margen * 2.0).collect();
        let (izq, der) = (x0 + self.px(36.0), x1 - self.px(10.0));
        // Si no cabe, se ocultan las carpetas más lejanas tras "…", que sube hasta ellas.
        let mut primera = migas.len() - 1;
        let mut total = anchos[primera];
        while primera > 0 && total + sep + anchos[primera - 1] <= der - izq - self.px(40.0) {
            primera -= 1;
            total += sep + anchos[primera];
        }
        let mut visibles: Vec<(String, Zona, f32)> = Vec::new();
        if primera > 0 {
            let destino = migas[primera.min(carpetas) - 1].1.clone();
            visibles.push(("…".into(), destino, margen * 2.0 + self.px(14.0)));
        }
        visibles.extend(migas.into_iter().zip(anchos).skip(primera).map(|((s, z), a)| (s, z, a)));
        self.icono(x0 + self.px(20.0), y, CARPETA, 14.0, self.app.aspecto.acento);
        let (mut x, n) = (izq, visibles.len());
        for (i, (s, z, a)) in visibles.into_iter().enumerate() {
            let fin = der.min(x + a);
            if fin - x < margen * 2.0 {
                break;
            }
            let r = rect(x, y - self.px(13.0), fin, y + self.px(13.0));
            if self.zona(r, z) {
                self.g.caja(r, self.px(6.0), self.app.aspecto.elegido);
            }
            let color = if i + 1 == n { texto } else { tenue };
            self.texto(&s, 14.0, rect(x + margen, r.top, fin - self.px(3.0), r.bottom), color, Alinear::Izquierda);
            x = fin;
            if i + 1 < n {
                self.texto("›", 14.0, rect(x, r.top, x + sep, r.bottom), tenue, Alinear::Centro);
                x += sep;
            }
        }
    }

    fn lateral(&mut self, x1: f32, y0: f32, y1: f32) {
        let a = self.app.aspecto.clone();
        self.panel(rect(self.px(8.0), y0, x1, y1), self.px(14.0));
        self.zona(rect(self.px(8.0), y0, x1, y1), Zona::Nada);
        let h = self.px(12.0);
        self.texto(self.app.textos().archivos, 13.0, rect(self.px(20.0), y0 + self.px(18.0) - h, x1, y0 + self.px(18.0) + h), a.tenue, Alinear::Izquierda);
        let (arriba, fila) = (y0 + self.px(34.0), self.px(40.0));
        let dir = self.app.carpeta_visible();
        let ncarpetas = self.app.carpetas.len();
        let total = ncarpetas + self.app.archivos.len();
        let visibles = (((y1 - arriba) / fila).floor() as usize).max(1);
        // Al cambiar de archivo, la lista lo sigue.
        if self.app.seguir
            && let Some(i) = self.app.posicion().map(|i| i + ncarpetas)
        {
            if i < self.app.desplazamiento || i >= self.app.desplazamiento + visibles {
                self.app.desplazamiento = i;
            }
            self.app.seguir = false;
        }
        self.app.desplazamiento = self.app.desplazamiento.min(total.saturating_sub(visibles));
        self.app.area_lista = Some(rect(0.0, y0, x1, y1));
        for n in self.app.desplazamiento..total.min(self.app.desplazamiento + visibles) {
            let es_carpeta = n < ncarpetas;
            let ruta = if es_carpeta { self.app.carpetas[n].clone() } else { self.app.archivos[n - ncarpetas].clone() };
            let y = arriba + (n - self.app.desplazamiento) as f32 * fila;
            let actual = self.app.archivo.as_ref() == Some(&ruta);
            let r = rect(self.px(14.0), y, x1 - self.px(6.0), y + fila - self.px(2.0));
            let z = if es_carpeta { Zona::Carpeta(Some(ruta.clone())) } else { Zona::Abrir(ruta.clone()) };
            let encima = self.zona(r, z);
            if actual || encima {
                self.g.caja(r, self.px(10.0), if actual { a.elegido } else { a.hover });
            }
            if actual {
                self.g.caja(rect(r.left, y + self.px(8.0), r.left + self.px(3.0), y + fila - self.px(10.0)), self.px(2.0), a.acento);
            }
            let (tw, th) = (self.px(40.0), self.px(30.0));
            let (tx, ty) = (self.px(24.0), y + ((fila - self.px(2.0) - th) / 2.0).floor());
            let marco = rect(tx, ty, tx + tw, ty + th);
            if es_carpeta {
                self.icono(tx + tw / 2.0, ty + th / 2.0, CARPETA, 18.0, a.tenue);
            } else if let Some((bmp, w, h)) = self.app.miniatura(&ruta) {
                // Recorte centrado con la proporción del marco.
                let (w, h) = (w as f32, h as f32);
                let e = (tw / w).max(th / h);
                let (cw, ch) = (tw / e, th / e);
                let origen = rect((w - cw) / 2.0, (h - ch) / 2.0, (w + cw) / 2.0, (h + ch) / 2.0);
                self.g.recortar(marco);
                self.g.imagen(&bmp, marco, 0.0, false, Some(origen), false);
                self.g.soltar_recorte();
                let fondo = if actual { a.elegido } else if encima { a.hover } else { a.barra };
                self.g.esquinas(marco, self.px(5.0), fondo);
            } else {
                let icono = if es_video(&ruta) { VIDEO } else if files::es_audio(&ruta) { AUDIO } else { FOTO };
                self.icono(tx + tw / 2.0, ty + th / 2.0, icono, 16.0, a.acento);
            }
            self.texto(&nombre(&ruta), 14.0, rect(tx + tw + self.px(10.0), y, r.right - self.px(6.0), y + fila - self.px(2.0)), a.texto, Alinear::Izquierda);
        }
        if total == 0 && dir.is_some() {
            self.texto(self.app.textos().vacia, 13.0, rect(self.px(24.0), arriba, x1, arriba + fila), a.tenue, Alinear::Izquierda);
        }
    }

    fn estado(&mut self, ancho: f32, y0: f32, y1: f32) {
        let tenue = self.app.aspecto.tenue;
        let n = self.app.posicion().map_or(0, |i| i + 1);
        let total = if self.app.explorando.is_none() { self.app.archivos.len() } else { 0 };
        let r = rect(self.px(16.0), y0, ancho - self.px(16.0), y1);
        if total > 0 {
            self.texto(&format!("{n} {} {total}", self.app.textos().de), 12.0, r, tenue, Alinear::Izquierda);
        }
        if self.app.archivo.is_none() {
            return;
        }
        let (mut x, y) = (ancho - self.px(28.0), (y0 + y1) / 2.0);
        let texto = self.app.aspecto.texto;
        for (ch, z) in self.de_vista().into_iter().rev() {
            self.boton(x, y, ch, z, texto);
            x -= self.px(36.0);
        }
        let r = rect(r.left, y0, x, y1);
        let Some(a) = &self.app.archivo else { return };
        let mut partes = vec![extension(a).to_uppercase()];
        let (w, h) = self.app.medidas();
        if w > 0 {
            partes.push(format!("{w} × {h}"));
        }
        if let Some(b) = self.app.bytes {
            partes.push(files::peso(b));
        }
        if w > 0 && matches!(self.app.contenido, Contenido::Foto(_)) {
            partes.push(format!("{:.0}%", self.app.ampliacion * 100.0));
        }
        self.texto(&partes.join("    "), 12.0, r, tenue, Alinear::Derecha);
    }

    /// Corta un texto largo (una ruta) en los renglones que quepan.
    fn renglones(&mut self, s: &str, medida: f32, ancho: f32) -> Vec<String> {
        let medida = medida * self.app.escala * self.app.aspecto.escala_texto;
        let mut v = vec![String::new()];
        for c in s.chars() {
            let ultimo = v.last_mut().unwrap();
            ultimo.push(c);
            if ultimo.chars().count() > 1 && self.g.ancho_texto(ultimo, &self.app.aspecto.letra, medida) > ancho {
                ultimo.pop();
                v.push(c.to_string());
            }
        }
        v
    }

    fn informacion(&mut self, r: D2D_RECT_F) {
        self.panel(r, self.px(14.0));
        self.zona(r, Zona::Nada);
        // Con la carpeta muy larga y la ventana baja, lo que no quepa no se sale del panel.
        self.g.recortar(r);
        let a = self.app.aspecto.clone();
        let t = self.app.textos();
        let (x0, x1) = (r.left + self.px(16.0), r.right - self.px(16.0));
        let fila = self.px(20.0);
        let mut y = r.top + self.px(14.0);
        self.texto(t.info, 16.0, rect(x0, y, x1, y + fila), a.texto, Alinear::Izquierda);
        y += self.px(36.0);
        let Some(ruta) = self.app.archivo.clone() else { return };
        let (w, h) = self.app.medidas();
        let (titulo, artista, album) = match &self.app.contenido {
            Contenido::Video(v) => v.audio.as_ref().map(|a| (a.titulo.clone(), a.artista.clone(), a.album.clone())).unwrap_or_default(),
            _ => Default::default(),
        };
        let [camara, tomada, exposicion] = self.app.toma.get_or_insert_with(|| crate::acciones::toma(&ruta)).clone();
        let datos = [
            (t.nombre, nombre(&ruta)),
            (t.titulo, titulo),
            (t.artista, artista),
            (t.album, album),
            (t.fecha, self.app.fecha.clone()),
            (t.medidas, if w > 0 { format!("{w} × {h}") } else { String::new() }),
            (t.peso, self.app.bytes.map(files::peso).unwrap_or_default()),
            (t.tomada, tomada),
            (t.camara, camara),
            (t.exposicion, exposicion),
            (t.carpeta, ruta.parent().map(|p| p.display().to_string()).unwrap_or_default()),
        ];
        for (titulo, valor) in datos {
            if valor.is_empty() {
                continue;
            }
            self.texto(titulo, 12.0, rect(x0, y, x1, y + fila), a.tenue, Alinear::Izquierda);
            y += fila;
            for l in self.renglones(&valor, 13.0, x1 - x0) {
                self.texto(&l, 13.0, rect(x0, y, x1, y + fila), a.texto, Alinear::Izquierda);
                y += fila;
            }
            y += self.px(10.0);
        }
        for (s, z) in [(t.copiar, Zona::Copiar), (t.ubicacion, Zona::Ubicacion)] {
            let b = rect(x0, y, x1, y + self.px(32.0));
            if self.zona(b, z) {
                self.g.caja(b, self.px(8.0), a.elegido);
            }
            self.g.contorno(b, self.px(8.0), a.borde, 1.0);
            self.texto(s, 13.0, b, a.texto, Alinear::Centro);
            y += self.px(40.0);
        }
        self.g.soltar_recorte();
    }

    fn deslizador(&mut self, x0: f32, x1: f32, y: f32, f: f32) {
        let (borde, acento) = (self.app.aspecto.borde, self.app.aspecto.acento);
        let h = self.px(2.0);
        self.g.caja(rect(x0, y - h, x1, y + h), h, borde);
        if f > 0.0 {
            self.g.caja(rect(x0, y - h, x0 + (x1 - x0) * f, y + h), h, acento);
        }
    }

    /// Barra de reproducción centrada en la altura `y`.
    fn reproduccion(&mut self, x0: f32, x1: f32, y: f32) {
        let Contenido::Video(v) = &self.app.contenido else { return };
        // SAFETY: consultas al motor de video.
        let (t, d, pausado) = unsafe { (v.motor.GetCurrentTime(), v.motor.GetDuration(), !v.reproduciendo()) };
        let a = self.app.aspecto.clone();
        self.boton(x0 + self.px(24.0), y, if pausado { PLAY } else { PAUSA }, Zona::Pausa, a.acento);
        let (va, vb) = (x1 - self.px(104.0), x1 - self.px(20.0));
        let mudo = self.app.silencio;
        self.boton(va - self.px(24.0), y, if mudo { MUDO } else { VOLUMEN }, Zona::Silencio, a.texto);
        let nivel = if mudo { 0.0 } else { self.app.volumen as f32 };
        self.deslizador(va, vb, y, nivel);
        let (perilla, k) = (va + (vb - va) * nivel, self.px(5.0));
        self.g.caja(rect(perilla - k, y - k, perilla + k, y + k), k, a.texto);
        self.zona(rect(va - self.px(6.0), y - self.px(12.0), vb + self.px(6.0), y + self.px(12.0)), Zona::Volumen);
        self.app.pista_volumen = (va, vb);
        self.app.area_volumen = Some(rect(va - self.px(40.0), y - self.px(16.0), x1, y + self.px(16.0)));
        let h = self.px(12.0);
        self.texto(&reloj(t), 12.0, rect(x0 + self.px(48.0), y - h, x0 + self.px(100.0), y + h), a.tenue, Alinear::Izquierda);
        self.texto(&reloj(d), 12.0, rect(x1 - self.px(284.0), y - h, x1 - self.px(232.0), y + h), a.tenue, Alinear::Derecha);
        let repetir = if self.app.repetir { a.acento } else { a.tenue };
        self.boton(x1 - self.px(208.0), y, REPETIR, Zona::Repetir, repetir);
        let caja = rect(x1 - self.px(188.0), y - self.px(14.0), x1 - self.px(146.0), y + self.px(14.0));
        if self.zona(caja, Zona::Velocidad) {
            self.g.caja(caja, self.px(6.0), a.elegido);
        }
        let rapidez = format!("{}×", self.app.velocidad);
        self.texto(&rapidez, 12.0, caja, a.texto, Alinear::Centro);
        let (ta, tb) = (x0 + self.px(100.0), x1 - self.px(292.0));
        if tb > ta {
            let f = if d.is_finite() && d > 0.0 { (t / d).clamp(0.0, 1.0) as f32 } else { 0.0 };
            self.deslizador(ta, tb, y, f);
            self.zona(rect(ta, y - h, tb, y + h), Zona::Tiempo);
            self.app.pista_tiempo = (ta, tb);
        }
    }

    fn botones_ventana(&mut self, ancho: f32, alto: f32) {
        let texto = self.app.aspecto.texto;
        let ventana = [
            (MINIMIZAR, Zona::Minimizar),
            (if self.app.maximizada || self.app.completa { RESTAURAR } else { MAXIMIZAR }, Zona::Maximizar),
            (CERRAR, Zona::Cerrar),
        ];
        for (i, (ch, z)) in ventana.into_iter().enumerate() {
            let x0 = ancho - self.px(46.0) * (3 - i) as f32;
            let r = rect(x0, 0.0, x0 + self.px(46.0), alto - 1.0);
            let cerrar = matches!(z, Zona::Cerrar);
            let encima = self.zona(r, z);
            if encima {
                self.g.caja(r, 0.0, if cerrar { [0.77, 0.17, 0.11] } else { self.app.aspecto.elegido });
            }
            self.icono(x0 + self.px(23.0), alto / 2.0, ch, 10.0, if cerrar && encima { [1.0; 3] } else { texto });
        }
    }

    /// En pantalla completa: una sola barra flotante.
    fn flotante(&mut self, ancho: f32, alto: f32) {
        let mut botones = vec![(ANTERIOR, Zona::Anterior), (SIGUIENTE, Zona::Siguiente)];
        botones.extend(self.de_vista());
        botones.extend(self.de_archivo());
        let (paso, medio, y) = (self.px(40.0), ancho / 2.0, alto - self.px(36.0));
        let mitad = botones.len() as f32 * paso / 2.0 + self.px(6.0);
        let caja = rect(medio - mitad, y - self.px(24.0), medio + mitad, y + self.px(24.0));
        self.panel(caja, self.px(10.0));
        self.zona(caja, Zona::Nada);
        let texto = self.app.aspecto.texto;
        for (i, (ch, z)) in botones.into_iter().enumerate() {
            self.boton(medio - mitad + self.px(6.0) + (i as f32 + 0.5) * paso, y, ch, z, texto);
        }
        if matches!(self.app.contenido, Contenido::Video(_)) {
            let w = self.px(640.0).min(ancho - self.px(32.0));
            let vy = y - self.px(56.0);
            let caja = rect(medio - w / 2.0, vy - self.px(22.0), medio + w / 2.0, vy + self.px(22.0));
            self.panel(caja, self.px(10.0));
            self.zona(caja, Zona::Nada);
            self.reproduccion(caja.left, caja.right, vy);
        }
    }

    /// El aviso de la primera vez, centrado donde va la foto.
    fn bienvenida(&mut self) {
        let a = self.app.aspecto.clone();
        let t = self.app.textos();
        let m = self.app.area_media;
        let (medio, y) = ((m.left + m.right) / 2.0, (m.top + m.bottom) / 2.0);
        let caja = rect(medio - self.px(190.0), y - self.px(58.0), medio + self.px(190.0), y + self.px(58.0));
        self.panel(caja, self.px(12.0));
        self.zona(caja, Zona::Nada);
        self.texto(t.pregunta, 13.0, rect(caja.left, caja.top + self.px(12.0), caja.right, caja.top + self.px(40.0)), a.texto, Alinear::Centro);
        self.texto(t.nota, 11.0, rect(caja.left, caja.top + self.px(40.0), caja.right, caja.top + self.px(60.0)), a.tenue, Alinear::Centro);
        for (s, z, x, marco) in [(t.ahora_no, Zona::AhoraNo, -124.0, a.borde), (t.elegir, Zona::Elegir, 4.0, a.acento)] {
            let b = rect(medio + self.px(x), caja.bottom - self.px(44.0), medio + self.px(x + 120.0), caja.bottom - self.px(12.0));
            if self.zona(b, z) {
                self.g.caja(b, self.px(8.0), a.elegido);
            }
            self.g.contorno(b, self.px(8.0), marco, 1.0);
            self.texto(s, 13.0, b, a.texto, Alinear::Centro);
        }
    }

    /// La tarjeta para cambiar el nombre, centrada donde va la foto.
    fn renombrando(&mut self) {
        let Some(c) = &self.app.nombre_nuevo else { return };
        let (todo, completo) = (c.todo, c.texto());
        let antes: String = c.letras[..c.cursor].iter().collect();
        let a = self.app.aspecto.clone();
        let t = self.app.textos();
        let ext = self.app.archivo.as_ref().map(|p| format!(".{}", extension(p))).unwrap_or_default();
        let m = self.app.area_media;
        let (medio, y) = ((m.left + m.right) / 2.0, (m.top + m.bottom) / 2.0);
        let caja = rect(medio - self.px(220.0), y - self.px(52.0), medio + self.px(220.0), y + self.px(52.0));
        self.panel(caja, self.px(12.0));
        self.zona(caja, Zona::Nada);
        self.texto(t.renombrar, 13.0, rect(caja.left + self.px(16.0), caja.top + self.px(12.0), caja.right, caja.top + self.px(36.0)), a.texto, Alinear::Izquierda);
        let campo = rect(caja.left + self.px(16.0), caja.top + self.px(48.0), caja.right - self.px(76.0), caja.top + self.px(84.0));
        self.g.contorno(campo, self.px(8.0), a.acento, 1.0);
        self.texto(&ext, 13.0, rect(campo.right + self.px(8.0), campo.top, caja.right - self.px(8.0), campo.bottom), a.tenue, Alinear::Izquierda);
        let medida = 13.0 * self.app.escala * self.app.aspecto.escala_texto;
        let (x0, x1) = (campo.left + self.px(10.0), campo.right - self.px(10.0));
        let hasta = self.g.ancho_texto(&antes, &self.app.aspecto.letra, medida);
        // Un nombre largo se corre para que el cursor siempre se vea.
        let corre = (hasta - (x1 - x0)).max(0.0);
        self.g.recortar(rect(x0, campo.top, x1 + 2.0, campo.bottom));
        if todo {
            let ancho = self.g.ancho_texto(&completo, &self.app.aspecto.letra, medida);
            self.g.caja(rect(x0, campo.top + self.px(8.0), x0 + ancho, campo.bottom - self.px(8.0)), 0.0, a.elegido);
        }
        self.texto(&completo, 13.0, rect(x0 - corre, campo.top, x0 + self.px(4000.0), campo.bottom), a.texto, Alinear::Izquierda);
        let cursor = x0 + hasta - corre;
        self.g.caja(rect(cursor, campo.top + self.px(9.0), cursor + 1.0, campo.bottom - self.px(9.0)), 0.0, a.texto);
        self.g.soltar_recorte();
    }

    /// El menú de clic derecho, donde se pulsó.
    fn menu_contextual(&mut self, ancho: f32, alto: f32) {
        let Some(punto) = self.app.menu else { return };
        let a = self.app.aspecto.clone();
        let t = self.app.textos();
        let fija = self.app.puede_recortar();
        let audio = self.app.es_audio();
        // `None` es una raya entre grupos.
        let mut filas = vec![
            Some((COMPARTIR, t.compartir, Opcion::Compartir)),
            Some((COPIAR, t.copiar_imagen, Opcion::Copiar)),
            Some((RUTA, t.copiar, Opcion::CopiarRuta)),
            None,
            Some((ABRIR_CON, t.abrir_con, Opcion::AbrirCon)),
            Some((CARPETA, t.ubicacion, Opcion::Ubicacion)),
        ];
        if !audio {
            filas.extend([None, Some((GIRAR, t.girar, Opcion::Girar))]);
            if matches!(self.app.contenido, Contenido::Foto(_)) {
                filas.push(Some((VOLTEAR, t.voltear, Opcion::Voltear)));
                filas.push(Some((GOTA, t.cuentagotas, Opcion::Cuentagotas)));
            }
            if self.app.se_exporta() {
                filas.push(Some((GUARDAR_GIRO, t.guardar_como, Opcion::GuardarComo)));
            }
            if self.app.archivos.len() > 1 {
                filas.push(Some((DOS, t.comparar, Opcion::Comparar)));
            }
        }
        filas.push(None);
        if fija {
            filas.push(Some((RECORTAR, t.recortar, Opcion::Recortar)));
            filas.push(Some((FOTO, t.fondo, Opcion::Fondo)));
        }
        if self.app.puede_guardar_giro() {
            filas.push(Some((GUARDAR_GIRO, t.guardar_giro, Opcion::GuardarGiro)));
        }
        if self.app.archivos.len() > 1 {
            filas.push(Some((PRESENTAR, t.presentacion, Opcion::Presentacion)));
        }
        if self.app.hay_cuadro() {
            filas.push(Some((FOTO, t.guardar_cuadro, Opcion::GuardarCuadro)));
        }
        if matches!(self.app.contenido, Contenido::Foto(_)) {
            filas.push(Some((IMPRIMIR, t.imprimir, Opcion::Imprimir)));
        }
        let orden = match self.app.orden {
            files::Orden::Nombre => t.orden_nombre,
            files::Orden::Fecha => t.orden_fecha,
            files::Orden::Peso => t.orden_peso,
        };
        filas.push(Some((ORDEN, orden, Opcion::Orden)));
        filas.extend([None, Some((NOMBRE, t.renombrar, Opcion::Renombrar)), Some((ELIMINAR, t.borrar, Opcion::Eliminar))]);
        filas.extend([None, Some((if self.app.ampliar { MARCADO } else { SIN_MARCAR }, t.ampliar, Opcion::Ampliar))]);
        filas.push(Some((TECLADO, t.atajos, Opcion::Atajos)));
        filas.push(Some((AJUSTES, t.predeterminado, Opcion::Predeterminado)));
        let (fila, raya, m) = (self.px(32.0), self.px(9.0), self.px(6.0));
        let mide = |f: &[Option<(char, &str, Opcion)>]| f.iter().map(|f| if f.is_some() { fila } else { raya }).sum::<f32>();
        // Si no cabe de alto, en dos columnas, cortando por una raya.
        let corte = if mide(&filas) + m * 2.0 <= alto {
            filas.len()
        } else {
            (0..filas.len())
                .filter(|&i| filas[i].is_none())
                .min_by_key(|&i| mide(&filas[..i]).max(mide(&filas[i + 1..])) as i32)
                .unwrap_or(filas.len())
        };
        let h = mide(&filas[..corte]).max(mide(filas.get(corte + 1..).unwrap_or_default())) + m * 2.0;
        let columna = self.px(230.0);
        let w = if corte < filas.len() { columna * 2.0 } else { columna };
        let (x0, mut y) = crate::acciones::colocar(punto, w, h, (ancho, alto));
        let caja = rect(x0, y, x0 + w, y + h);
        self.panel(caja, self.px(12.0));
        self.zona(caja, Zona::Nada);
        y += m;
        let (arriba, mut x) = (y, x0);
        for (i, f) in filas.into_iter().enumerate() {
            if i == corte {
                (x, y) = (x0 + columna, arriba);
                continue;
            }
            let w = columna;
            let Some((ch, nombre, opcion)) = f else {
                let medio = y + (raya / 2.0).floor();
                self.g.caja(rect(x + m, medio, x + w - m, medio + 1.0), 0.0, a.borde);
                y += raya;
                continue;
            };
            let r = rect(x + m, y, x + w - m, y + fila);
            if self.zona(r, Zona::Menu(opcion)) {
                self.g.caja(r, self.px(8.0), a.elegido);
            }
            self.icono(r.left + self.px(18.0), y + fila / 2.0, ch, 14.0, a.texto);
            self.texto(nombre, 13.0, rect(r.left + self.px(38.0), y, r.right - self.px(6.0), y + fila), a.texto, Alinear::Izquierda);
            y += fila;
        }
    }

    /// Carátula (o icono musical) y metadatos de un archivo de sonido, centrados en `area`.
    fn audio(&mut self, area: D2D_RECT_F) {
        let Contenido::Video(v) = &mut self.app.contenido else { return };
        let caratula = v.caratula(self.g);
        let (mut titulo, artista, album) = v
            .audio
            .as_ref()
            .map(|a| (a.titulo.clone(), a.artista.clone(), a.album.clone()))
            .unwrap_or_default();
        if titulo.is_empty() {
            titulo = self
                .app
                .archivo
                .as_deref()
                .and_then(|p| p.file_stem())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
        }
        let sub = [artista.as_str(), album.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ");
        let a = self.app.aspecto.clone();
        let (aw, ah) = ((area.right - area.left).max(1.0), (area.bottom - area.top).max(1.0));
        let (cx, cy) = ((area.left + area.right) / 2.0, (area.top + area.bottom) / 2.0);
        let h_titulo = if titulo.is_empty() { 0.0 } else { self.px(26.0) };
        let h_sub = if sub.is_empty() { 0.0 } else { self.px(22.0) };
        let sep = if h_titulo > 0.0 { self.px(18.0) } else { 0.0 };
        let texto_total = sep + h_titulo + h_sub;
        self.g.recortar(area);
        let mut y_texto = if let Some((bmp, w, h)) = caratula {
            let tope = (aw - self.px(48.0)).min(ah - texto_total - self.px(32.0)).min(self.px(340.0)).max(self.px(64.0));
            let e = (tope / w.max(1) as f32).min(tope / h.max(1) as f32).min(2.0 * self.app.escala);
            let (dw, dh) = (w as f32 * e, h as f32 * e);
            let top = (cy - (dh + texto_total) / 2.0).max(area.top + self.px(8.0));
            let marco = rect(cx - dw / 2.0, top, cx + dw / 2.0, top + dh);
            self.g.imagen(&bmp, marco, 0.0, false, None, false);
            let radio = self.px(12.0).min(dw.min(dh) / 4.0);
            self.g.esquinas(marco, radio, a.fondo);
            self.g.contorno(marco, radio, a.borde, 1.0);
            marco.bottom + sep
        } else {
            let lado = (aw - self.px(48.0)).min(ah - texto_total - self.px(32.0)).min(self.px(164.0)).max(self.px(64.0));
            let top = (cy - (lado + texto_total) / 2.0).max(area.top + self.px(8.0));
            let marco = rect(cx - lado / 2.0, top, cx + lado / 2.0, top + lado);
            self.panel(marco, self.px(24.0).min(lado / 4.0));
            let medida = 52.0 * (lado / self.px(164.0)) * self.app.escala;
            self.g.texto(&AUDIO.to_string(), ICONOS, medida, marco, a.acento, Alinear::Centro);
            marco.bottom + sep
        };
        let (x0, x1) = (area.left + self.px(24.0), area.right - self.px(24.0));
        if x1 > x0 {
            if !titulo.is_empty() && y_texto + h_titulo <= area.bottom {
                self.texto(&titulo, 16.0, rect(x0, y_texto, x1, y_texto + h_titulo), a.texto, Alinear::Centro);
                y_texto += h_titulo;
            }
            if !sub.is_empty() && y_texto + h_sub <= area.bottom {
                self.texto(&sub, 13.0, rect(x0, y_texto, x1, y_texto + h_sub), a.tenue, Alinear::Centro);
            }
        }
        self.g.soltar_recorte();
        self.subtitulo(area);
    }

    /// La foto o el cuadro de video, ajustado a `area` con zoom, giro y desplazamiento.
    fn archivo(&mut self, area: D2D_RECT_F) {
        self.app.area_media = area;
        if self.app.es_audio() {
            self.audio(area);
            return;
        }
        let (bmp, giro_propio) = match &mut self.app.contenido {
            Contenido::Foto(f) => (f.cuadros.get(self.app.cuadro).map(|c| c.0.clone()), f.giro),
            Contenido::Video(v) => (v.cuadro(self.g), 0.0),
            _ => (None, 0.0),
        };
        let Some(bmp) = bmp else { return };
        let (w, h) = self.app.medidas();
        // Comparando, la foto abierta va a la izquierda y la otra a la derecha, con el mismo zoom.
        let mitad = self.app.comparar.is_some();
        let area = if mitad { rect(area.left, area.top, ((area.left + area.right) / 2.0).floor(), area.bottom) } else { area };
        self.app.area_media = area;
        let (giro, espejo) = {
            let _ = giro_propio;
            self.app.postura()
        };
        let tumbada = (giro / 90.0).round() as i32 % 2 != 0;
        let (vw, vh) = if tumbada { (h, w) } else { (w, h) };
        let (aw, ah) = (area.right - area.left, area.bottom - area.top);
        let (zoom, despl) = self.app.vista_zoom();
        let (vw, vh) = (vw as f32, vh as f32);
        let base = self.app.encaje().0;
        let e = base * 2f32.powf(zoom);
        let meta = base * 2f32.powf(self.app.zoom);
        self.app.ampliacion = meta;
        self.app.despl = files::limitar(self.app.despl, (vw * meta, vh * meta), (aw, ah));
        // Mientras se desliza va en línea de un destino al otro. Limitarlo en cada cuadro daba
        // tirones de lado al cruzar el ancho de la ventana.
        let despl = if self.app.desde.is_some() { despl } else { self.app.despl };
        let (dw, dh) = (w as f32 * e, h as f32 * e);
        let (cx, cy) = ((area.left + area.right) / 2.0 + despl.0, (area.top + area.bottom) / 2.0 + despl.1);
        self.g.recortar(area);
        self.g.imagen(&bmp, rect(cx - dw / 2.0, cy - dh / 2.0, cx + dw / 2.0, cy + dh / 2.0), giro, espejo, None, self.app.desde.is_some());
        let (mw, mh) = if tumbada { (dh, dw) } else { (dw, dh) };
        self.app.vista = rect(cx - mw / 2.0, cy - mh / 2.0, cx + mw / 2.0, cy + mh / 2.0);
        self.g.soltar_recorte();
        // Fuera del recorte de dibujo: los tiradores asoman un poco.
        self.seleccion();
        self.subtitulo(area);
        if mitad {
            self.segunda(area, zoom, despl);
        }
        if let Some([r, g, b]) = self.app.color {
            let (x, y) = self.app.raton;
            let muestra = rect(x + self.px(14.0), y + self.px(14.0), x + self.px(38.0), y + self.px(38.0));
            self.g.caja(muestra, self.px(6.0), [r, g, b].map(|c| c as f32 / 255.0));
            self.g.contorno(muestra, self.px(6.0), [1.0; 3], 1.0);
            self.etiqueta(&format!("#{r:02X}{g:02X}{b:02X}"), x + self.px(82.0), y + self.px(26.0));
        }
    }
}

impl Lienzo<'_> {
    /// Todas las teclas, en dos columnas y en el centro.
    fn atajos(&mut self, ancho: f32, alto: f32) {
        let a = self.app.aspecto.clone();
        let t = self.app.textos();
        let todas = t.lista_atajos;
        let mitad = todas.len().div_ceil(2);
        let (fila, columna, margen) = (self.px(24.0), self.px(300.0).min(ancho / 2.0), self.px(16.0));
        let (w, h) = (columna * 2.0, fila * mitad as f32 + self.px(44.0) + margen * 2.0);
        let (x0, y0) = (((ancho - w) / 2.0).floor(), ((alto - h) / 2.0).max(0.0).floor());
        self.zona(rect(0.0, 0.0, ancho, alto), Zona::CerrarAtajos);
        self.panel(rect(x0, y0, x0 + w, y0 + h), self.px(14.0));
        self.texto(t.atajos, 16.0, rect(x0 + margen, y0 + margen, x0 + w - margen, y0 + margen + fila), a.texto, Alinear::Izquierda);
        for (i, (teclas, hace)) in todas.iter().enumerate() {
            let x = x0 + margen + columna * (i / mitad) as f32;
            let y = y0 + margen + self.px(44.0) + fila * (i % mitad) as f32;
            self.texto(teclas, 12.0, rect(x, y, x + self.px(118.0), y + fila), a.tenue, Alinear::Izquierda);
            self.texto(hace, 12.0, rect(x + self.px(122.0), y, x + columna - margen, y + fila), a.texto, Alinear::Izquierda);
        }
    }

    /// Lo que dice el video en este momento, abajo y centrado.
    fn subtitulo(&mut self, area: D2D_RECT_F) {
        let Contenido::Video(v) = &self.app.contenido else { return };
        if !self.app.con_subtitulos || self.app.subtitulos.is_empty() {
            return;
        }
        // SAFETY: consulta al motor de video.
        let t = unsafe { v.motor.GetCurrentTime() };
        let Some(dice) = self.app.subtitulos.iter().find(|s| t >= s.0 && t < s.1).map(|s| s.2.clone()) else { return };
        let lineas: Vec<&str> = dice.lines().collect();
        let mut y = area.bottom - self.px(28.0) - self.px(26.0) * (lineas.len() as f32 - 1.0);
        for linea in lineas {
            self.etiqueta(linea, (area.left + area.right) / 2.0, y);
            y += self.px(26.0);
        }
    }

    /// La foto con la que se compara, en la mitad derecha, y el nombre de cada una.
    fn segunda(&mut self, izq: D2D_RECT_F, zoom: f32, despl: (f32, f32)) {
        let Some((ruta, foto)) = &self.app.comparar else { return };
        let Some(bmp) = foto.cuadros.first().map(|c| c.0.clone()) else { return };
        let (w, h, giro, espejo, suyo) = (foto.ancho as f32, foto.alto as f32, foto.giro, foto.espejo, nombre(ruta));
        let area = rect(izq.right, izq.top, izq.right * 2.0 - izq.left, izq.bottom);
        let (vw, vh) = if (giro / 90.0).round() as i32 % 2 != 0 { (h, w) } else { (w, h) };
        let (aw, ah) = (area.right - area.left, area.bottom - area.top);
        let e = files::encaje((vw, vh), (aw, ah), false) * 2f32.powf(zoom);
        let despl = files::limitar(despl, (vw * e, vh * e), (aw, ah));
        let (cx, cy) = ((area.left + area.right) / 2.0 + despl.0, (area.top + area.bottom) / 2.0 + despl.1);
        self.g.recortar(area);
        self.g.imagen(&bmp, rect(cx - w * e / 2.0, cy - h * e / 2.0, cx + w * e / 2.0, cy + h * e / 2.0), giro, espejo, None, self.app.desde.is_some());
        self.g.soltar_recorte();
        self.g.caja(rect(izq.right, izq.top, izq.right + 1.0, izq.bottom), 0.0, self.app.aspecto.borde);
        let mio = self.app.archivo.as_deref().map(nombre).unwrap_or_default();
        let y = izq.bottom - self.px(18.0);
        for (s, cx) in [(mio, (izq.left + izq.right) / 2.0), (suyo, (area.left + area.right) / 2.0)] {
            self.etiqueta(&s, cx, y);
            self.zona(rect(cx - self.px(80.0), y - self.px(14.0), cx + self.px(80.0), y + self.px(14.0)), Zona::Comparando);
        }
    }
}

const FONDO_RECORTE: files::Rgb = [0.11, 0.11, 0.11];

fn area_de_fondo(a: D2D_RECT_F, aire: f32) -> D2D_RECT_F {
    rect(a.left - aire, a.top - aire, a.right + aire, a.bottom + aire)
}

pub fn dibujar(g: &mut Gfx, app: &mut App, ancho: f32, alto: f32) {
    // Antes de borrar las zonas: de ellas depende que el cursor esté sobre los controles.
    let controles = app.controles_visibles();
    app.zonas.clear();
    app.area_lista = None;
    app.area_volumen = None;
    let fondo = app.aspecto.fondo;
    g.empezar(fondo);
    let mut l = Lienzo { g, app };
    let tenue = l.app.aspecto.tenue;
    let centro = |l: &mut Lienzo, s: &str, r: D2D_RECT_F| l.texto(s, 18.0, r, tenue, Alinear::Centro);
    let vacio = matches!(l.app.contenido, Contenido::Nada) && l.app.explorando.is_none();
    let avisando = l.app.bienvenida && !l.app.completa;
    let mensaje = match &l.app.contenido {
        Contenido::Error(nombre) => Some(format!("{} {nombre}", l.app.textos().no_abre)),
        Contenido::Nada if !avisando => Some(l.app.textos().arrastra.to_string()),
        _ => None,
    };
    if l.app.completa {
        let arriba = if l.app.recortando { l.px(64.0) } else { 0.0 };
        let aire = if l.app.recortando { l.px(16.0) } else { 0.0 };
        let area = rect(aire, arriba + aire, ancho - aire, alto - aire);
        if l.app.recortando {
            l.g.caja(area_de_fondo(area, aire), 0.0, FONDO_RECORTE);
        }
        l.archivo(area);
        if let Some(m) = &mensaje {
            centro(&mut l, m, area);
        }
        if l.app.recortando {
            l.barra_recorte(ancho / 2.0, arriba / 2.0);
        } else if controles {
            l.flotante(ancho, alto);
        }
        // Los botones de ventana solo salen con el cursor en su esquina.
        let (x, y) = l.app.raton;
        let (w, h) = (l.px(46.0) * 3.0, l.px(40.0));
        if !l.app.recortando && x >= ancho - w && (0.0..h).contains(&y) {
            l.panel(rect(ancho - w, 0.0, ancho, h), 0.0);
            l.botones_ventana(ancho, h);
        }
    } else {
        let (cabeza, pie) = (l.px(52.0), l.px(36.0));
        l.app.cabeza = cabeza;
        let video = matches!(l.app.contenido, Contenido::Video(_));
        let lista = if l.app.paneles && !vacio { l.px(264.0) } else { 0.0 };
        let barra = if video { l.px(44.0) } else { 0.0 };
        let m = l.px(8.0);
        let info = if l.app.info && l.app.archivo.is_some() { l.px(280.0) } else { 0.0 };
        // Si los paneles no dejan sitio a la foto (o a la barra del video), flotan encima.
        let flota = ancho - lista - info < l.px(if video { 520.0 } else { 260.0 });
        let lado = if flota { 0.0 } else { lista };
        let derecha = if info > 0.0 && !flota { ancho - info - m } else { ancho };
        let fondo = alto - pie - if flota { barra } else { 0.0 };
        let hueco = if l.app.recortando { l.px(56.0) } else { 0.0 };
        let aire = if l.app.recortando { m } else { 0.0 };
        let area = rect(lado + m + aire, cabeza + m + aire, derecha - m - aire, alto - pie - barra - m - hueco - aire);
        if l.app.recortando {
            l.g.caja(area_de_fondo(area, aire), l.px(14.0), FONDO_RECORTE);
        }
        l.archivo(area);
        if l.app.recortando {
            l.barra_recorte((area.left + area.right) / 2.0, area.bottom + aire + hueco / 2.0);
        }
        if let Some(t) = &mensaje {
            centro(&mut l, t, area);
        }
        if !l.app.recortando {
            l.flechas(area);
        }
        l.superior(ancho, cabeza);
        if lista > 0.0 {
            l.lateral(lista, cabeza, fondo);
        }
        if video {
            let caja = rect(lado + m, alto - pie - barra, derecha - m, alto - pie);
            l.panel(caja, l.px(14.0));
            l.reproduccion(caja.left, caja.right, alto - pie - barra / 2.0);
        }
        if info > 0.0 {
            l.informacion(rect(ancho - info - m, cabeza, ancho - m, fondo));
        }
        if !vacio {
            l.estado(ancho, alto - pie, alto);
        }
    }
    if l.app.recortando && l.app.menu_proporcion {
        l.menu_proporciones();
    }
    if l.app.bienvenida && !l.app.completa && !l.app.recortando {
        l.bienvenida();
    }
    l.renombrando();
    l.menu_contextual(ancho, alto);
    l.pista(ancho, alto);
    if l.app.atajos {
        l.atajos(ancho, alto);
    }
    l.g.terminar();
}
