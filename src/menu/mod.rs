//! Opciones → Mods → Puente: los mods puestos, con quién se une cada uno y un interruptor.
//! Escribe el mismo archivo de excepciones que se puede editar a mano.
pub mod conectar;
pub mod conversor;
pub mod jugador;
pub mod puro;
mod tactil;
pub mod tactil_puro;
mod teclas;

use crate::{auto, formas, nucleo};
use crate::nucleo::puro::Excepciones;
use mod_api::client::widgets::ScreenWidget;
use mod_api::{ClientHost, DrawContext, Registrar, ScreenInitPostEvent, ServerHost, SoundPlay};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const YO: &str = "puente";
const FILA: f32 = 28.0;
const AVISO: f32 = 16.0;
const ARRIBA: f32 = 34.0;
const ABAJO: f32 = 30.0;
const BOTON: [f32; 2] = [46.0, 20.0];
/// Menos que esto es un toque; más, deslizar.
const TOQUE: f32 = 4.0;

/// Hay cambios que el mundo abierto aún no conoce.
static CAMBIOS: AtomicBool = AtomicBool::new(false);

pub fn registrar(r: &mut dyn Registrar) {
    if let Err(error) = r.register_config_screen(Arc::new(|_: &dyn ClientHost| true)) {
        log::warn!("puente: sin menú: {error}");
    }
}

/// Al empezar un turno: si se cerró el menú con cambios, el mundo se recarga como con `/reload`.
pub fn pulso(host: &mut dyn ServerHost) {
    if CAMBIOS.swap(false, Ordering::Relaxed) && !host.commands().run_command("reload") {
        nucleo::anotar("no se pudo recargar tras cambiar el menú: sal del mundo y vuelve a entrar".to_owned());
    }
}

/// Los dos archivos de excepciones, vistos desde la pantalla (son los de este aparato).
fn archivos(host: &dyn ClientHost) -> [PathBuf; 2] {
    auto::sitios_de_excepciones(host.config_dir(), &host.instance_dir())
}

fn tr(host: &dyn ClientHost, clave: &str) -> String {
    host.translate(clave).unwrap_or_else(|| clave.to_owned())
}

struct Fila {
    id: String,
    nombre: String,
    con: String,
    apagado: bool,
}

/// Con el mundo de otro, manda su servidor: aquí solo se mira.
fn de_otro(host: &dyn ClientHost) -> bool {
    host.local_player().is_some() && !nucleo::listo()
}

/// `siempre`: filas que ya se ven y no deben desaparecer al tocarlas.
fn filas(host: &dyn ClientHost, siempre: &[Fila]) -> Vec<Fila> {
    let mods = host.mods();
    let nombre = |id: &str| if id == "minecraft" { "Minecraft".to_owned() } else { mods.display_name(id).unwrap_or(id).to_owned() };
    let mut parejas = auto::parejas();
    formas::parejas(&mut parejas);
    let apagados: BTreeSet<String> = apagados(host);
    let conocen: BTreeSet<String> = nucleo::aceptados();
    let con_objetos = auto::mods_con_objetos();
    let mut filas: Vec<(bool, Fila)> = mods
        .ids()
        .filter(|id| *id != YO && *id != "minecraft" && host.on(id))
        // Las piezas sueltas (sin objetos) no tienen nada que conectar.
        .filter(|id| !nucleo::listo() || con_objetos.contains(*id) || conocen.contains(*id) || apagados.contains(*id) || siempre.iter().any(|f| f.id == *id))
        .map(|id| {
            let quienes: Vec<String> = puro::con_quien(&parejas, id).into_iter().filter(|q| !apagados.contains(q)).collect();
            let con = if apagados.contains(id) {
                tr(host, "puente.menu.apagado")
            } else if de_otro(host) {
                String::new()
            } else if !nucleo::listo() {
                tr(host, "puente.menu.sin_mundo")
            } else if quienes.is_empty() {
                tr(host, if conocen.contains(id) { "puente.menu.conoce" } else { "puente.menu.solo" })
            } else {
                tr(host, "puente.menu.con").replace("%s", &quienes.iter().map(|q| nombre(q)).collect::<Vec<_>>().join(", "))
            };
            (quienes.is_empty(), Fila { id: id.to_owned(), nombre: nombre(id), con, apagado: apagados.contains(id) })
        })
        .collect();
    // Un interruptor no debe moverse de sitio al tocarlo: solo se ordena al abrir.
    filas.sort_by_key(|(solo, f)| (*solo, f.nombre.to_lowercase()));
    filas.into_iter().map(|(_, f)| f).collect()
}

struct Lista {
    zona: [f32; 4],
    filas: Vec<Fila>,
    baja: f32,
    /// Dónde empezó el dedo y cuánto se ha movido.
    dedo: Option<([f32; 2], f32)>,
    fija: bool,
    aviso: Option<String>,
}

impl Lista {
    fn tope(&self) -> f32 {
        (self.filas.len() as f32 * FILA - self.zona[3]).max(0.0)
    }

    fn mover(&mut self, cuanto: f32) {
        self.baja = (self.baja + cuanto).clamp(0.0, self.tope());
    }

    fn boton(&self, i: usize) -> [f32; 4] {
        let [x, y, w, _] = self.zona;
        [x + w - BOTON[0] - 8.0, y + i as f32 * FILA - self.baja + (FILA - BOTON[1]) / 2.0, BOTON[0], BOTON[1]]
    }

    /// Tocar en cualquier parte de la fila vale: en un teléfono el botón es pequeño.
    fn tocar(&mut self, host: &mut dyn ClientHost, y: f32) {
        // El aviso tapa una fila: tocarlo lo quita, no cambia lo de debajo.
        if self.aviso.is_some() && y >= self.zona[1] + self.zona[3] - AVISO {
            self.aviso = None;
            return;
        }
        let i = ((y - self.zona[1] + self.baja) / FILA).floor();
        let Some(f) = self.filas.get(i.max(0.0) as usize).filter(|_| i >= 0.0 && !self.fija) else { return };
        let (id, apagar) = (f.id.clone(), !f.apagado);
        match cambiar(host, &id, apagar) {
            Ok(()) => {
                CAMBIOS_AQUI.store(true, Ordering::Relaxed);
                let mut nuevas = filas(host, &self.filas);
                nuevas.sort_by_key(|n| self.filas.iter().position(|v| v.id == n.id).unwrap_or(usize::MAX));
                self.filas = nuevas;
                self.aviso = None;
            }
            Err(archivo) => self.aviso = Some(tr(host, "puente.menu.mal").replace("%s", &archivo)),
        }
        host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click").with_volume(0.25), 0);
    }
}

/// Cambios hechos con el menú todavía abierto.
static CAMBIOS_AQUI: AtomicBool = AtomicBool::new(false);

/// Todo se comprueba antes de escribir nada. El error es el archivo que hay que arreglar.
fn cambiar(host: &dyn ClientHost, id: &str, apagar: bool) -> Result<(), String> {
    let [config, telefono] = archivos(host);
    // Se apaga en el del teléfono; se enciende quitándolo de los dos.
    let cuales = if apagar { vec![telefono] } else { vec![config, telefono] };
    let mut nuevos = Vec::new();
    for archivo in cuales {
        let nuevo = formas::leer_texto(&archivo).and_then(|texto| {
            // Con las reglas del núcleo: un archivo que él rechaza entero no serviría de nada.
            texto.as_deref().map_or(Ok(()), |t| Excepciones::default().sumar(t))?;
            puro::poner_mod(texto.as_deref(), id, apagar)
        });
        match nuevo {
            Ok(nuevo) => nuevos.extend(nuevo.map(|t| (archivo, t))),
            Err(e) => return Err(culpable(&archivo, &e)),
        }
    }
    nuevos.iter().try_for_each(|(a, t)| formas::escribir_texto(a, t).map_err(|e| culpable(a, &e)))
}

fn culpable(archivo: &Path, error: &str) -> String {
    log::warn!("puente: menú: {}: {error}", archivo.display());
    archivo.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Lo que el núcleo entiende de los dos archivos.
fn apagados(host: &dyn ClientHost) -> BTreeSet<String> {
    let mut exc = Excepciones::default();
    for texto in archivos(host).iter().filter_map(|a| std::fs::read_to_string(a).ok()) {
        let _ = exc.sumar(&texto); // el núcleo ya avisa de los malos
    }
    exc.apagados().0
}

/// Se cerró el mundo: lo pendiente ya no hace falta, el siguiente lo lee todo al abrir.
pub fn parar() {
    CAMBIOS.store(false, Ordering::Relaxed);
}

/// Los botones de debajo de la lista.
#[derive(Clone, Debug, PartialEq)]
enum Abajo {
    Jugador,
    Conectar,
    Teclas,
    Listo,
}

/// Se llegó a la del jugador o a la de conectar desde la lista: al terminar se vuelve a ella.
static DESDE_LISTA: AtomicBool = AtomicBool::new(false);

/// Qué se está viendo: el dedo es de la que había al ponerlo.
#[derive(Clone, Copy, PartialEq)]
enum Vista {
    Lista,
    Jugador,
    Conectar,
    Teclas,
}

fn vista() -> Vista {
    // Las que manda el servidor pueden llegar con cualquier otra delante.
    if jugador::es_esta() {
        Vista::Jugador
    } else if conectar::es_esta() {
        Vista::Conectar
    } else if teclas::es_esta() {
        Vista::Teclas
    } else {
        Vista::Lista
    }
}

/// La pantalla del menú: la lista de mods o, sin salir, las demás. El juego no abre
/// una pantalla del puente encima de otra, así que cambia ella misma.
struct Raiz {
    zona: [f32; 4],
    lista: Lista,
    abajo: tactil::Tactil<Abajo>,
    dedo_en: Vista,
}

impl ScreenWidget for Raiz {
    fn bounds(&self) -> [f32; 4] {
        self.zona
    }

    fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2], _: bool, _: bool, _: f32) {
        let [ancho, alto] = draw.size();
        draw.fill([0.0, 0.0, ancho, alto], 0xB010_1018);
        self.abajo.limpiar();
        match vista() {
            Vista::Jugador => return jugador::con_panel(self.zona, |p| p.pintar(host, draw, mouse)),
            Vista::Conectar => return conectar::con_panel(self.zona, |p| p.pintar(host, draw, mouse)),
            Vista::Teclas => return teclas::con_panel(host, self.zona, |p| p.pintar(host, draw, mouse)),
            Vista::Lista => {}
        }
        DESDE_LISTA.store(true, Ordering::Relaxed);
        let ayuda = if de_otro(host) { "puente.menu.de_otro" } else { "puente.menu.ayuda" };
        tactil::cabecera(draw, &tr(host, "puente.menu.titulo"), &tr(host, ayuda), tactil::GRIS);
        self.lista.pintar(host, draw, mouse);
        let [x, y, w, h] = self.zona;
        let mut botones = vec![("puente.jugador.titulo", tactil::VERDE, Abajo::Jugador), ("puente.conectar.titulo", tactil::VERDE, Abajo::Conectar), ("puente.teclas.titulo", tactil::VERDE, Abajo::Teclas), ("gui.done", tactil::PIEDRA, Abajo::Listo)];
        // Las mecánicas se leen del mundo: sin mundo no hay nada que enseñar.
        botones.retain(|(.., que)| !matches!(que, Abajo::Jugador | Abajo::Conectar) || host.local_player().is_some());
        // Cada uno, lo que pide su texto y una parte igual de lo que sobra.
        let mut medir = |cortos: bool| {
            let clave = |t: &str| if cortos { t.replace(".titulo", ".corto") } else { t.to_owned() };
            let textos: Vec<(String, f32)> = botones.iter().map(|(t, ..)| tr(host, &clave(t))).map(|t| (t.clone(), draw.text_width(&t))).collect();
            let sobra = (w - 6.0 * (textos.len() - 1) as f32 - textos.iter().map(|(_, a)| a).sum::<f32>()) / textos.len() as f32;
            (textos, sobra)
        };
        let (mut textos, mut sobra) = medir(false);
        // En una pantalla estrecha, nombres cortos.
        if sobra < 6.0 {
            (textos, sobra) = medir(true);
        }
        let mut bx = x;
        for ((_, color, que), (texto, ancho)) in botones.into_iter().zip(&textos) {
            self.abajo.boton(draw, [bx, y + h - 20.0, ancho + sobra, 20.0], texto, color, mouse, que);
            bx += ancho + sobra + 6.0;
        }
    }

    fn mouse_clicked(&mut self, host: &mut dyn ClientHost, mouse: [f32; 2], button: i32, _: u32, _: bool) -> bool {
        self.dedo_en = vista();
        match self.dedo_en {
            Vista::Jugador => return jugador::con_panel(self.zona, |p| p.pulsar(mouse, button)),
            Vista::Conectar => return conectar::con_panel(self.zona, |p| p.pulsar(mouse, button)),
            Vista::Teclas => return teclas::con_panel(host, self.zona, |p| p.pulsar(mouse, button)),
            Vista::Lista => {}
        }
        self.abajo.pulsar(mouse, button);
        self.lista.pulsar(mouse, button);
        button == 0
    }

    fn mouse_dragged(&mut self, host: &mut dyn ClientHost, _: [f32; 2], _: i32, delta: [f32; 2], _: u32) -> bool {
        match self.dedo_en {
            Vista::Jugador => return jugador::con_panel(self.zona, |p| p.arrastrar(delta)),
            Vista::Conectar => return conectar::con_panel(self.zona, |p| p.arrastrar(delta)),
            Vista::Teclas => return teclas::con_panel(host, self.zona, |p| p.arrastrar(delta)),
            Vista::Lista => {}
        }
        self.abajo.arrastrar(delta);
        self.lista.arrastrar(delta)
    }

    fn mouse_released(&mut self, host: &mut dyn ClientHost, _: [f32; 2], _: i32, _: u32) -> bool {
        if self.dedo_en == Vista::Teclas {
            let (mio, vuelve) = teclas::soltar(host);
            if vuelve {
                teclas::cerrar();
            }
            return mio;
        }
        if matches!(self.dedo_en, Vista::Jugador | Vista::Conectar) {
            let del_jugador = self.dedo_en == Vista::Jugador;
            let (mio, cierra) = if del_jugador { jugador::con_panel(self.zona, |p| p.soltar(host)) } else { conectar::con_panel(self.zona, |p| p.soltar(host)) };
            if cierra {
                jugador::cerrar();
                conectar::cerrar();
                if !DESDE_LISTA.load(Ordering::Relaxed) {
                    host.mod_screen_close(YO);
                }
            }
            return mio;
        }
        // Si otra pantalla llegó con el dedo puesto, ese toque ya no es de la lista.
        let fue_lista = vista() == Vista::Lista && self.lista.soltar(host);
        let (mio, que) = self.abajo.soltar(host);
        match que {
            Some(Abajo::Teclas) => teclas::abrir(),
            Some(Abajo::Listo) => host.mod_screen_close(YO),
            Some(Abajo::Conectar) if !conectar::pedir_abrir(host) => self.lista.aviso = Some(tr(host, "puente.jugador.sin_puente")),
            Some(Abajo::Jugador) if !jugador::pedir_abrir(host) => self.lista.aviso = Some(tr(host, "puente.jugador.sin_puente")),
            _ => {}
        }
        mio || fue_lista
    }

    fn mouse_scrolled(&mut self, host: &mut dyn ClientHost, mouse: [f32; 2], scroll: [f64; 2], _: u32) -> bool {
        match vista() {
            Vista::Jugador => return jugador::con_panel(self.zona, |p| p.rueda(mouse, scroll[1])),
            Vista::Conectar => return conectar::con_panel(self.zona, |p| p.rueda(mouse, scroll[1])),
            Vista::Teclas => return teclas::con_panel(host, self.zona, |p| p.rueda(mouse, scroll[1])),
            Vista::Lista => {}
        }
        self.lista.mover(-scroll[1] as f32 * FILA);
        true
    }
}

impl Lista {
    fn pintar(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2]) {
        let [x, y, w, h] = self.zona;
        draw.fill([x, y, w, h], 0x9000_0000);
        let (si, no) = (tr(host, "puente.menu.si"), tr(host, "puente.menu.no"));
        let este = &*self;
        let _ = draw.with_scissor(este.zona, &mut |draw| {
            for (i, f) in este.filas.iter().enumerate() {
                let fy = y + i as f32 * FILA - este.baja;
                if fy + FILA < y || fy > y + h {
                    continue;
                }
                let encima = mouse[0] >= x && mouse[0] < x + w && mouse[1] >= fy && mouse[1] < fy + FILA;
                if encima && !este.fija {
                    draw.fill([x, fy, w, FILA], 0x30FF_FFFF);
                }
                let ancho = w - BOTON[0] - 26.0;
                let corto = |t: &str| puro::que_quepa(t, ancho, |t| draw.text_width(t));
                let (nombre, con) = (corto(&f.nombre), corto(&f.con));
                let una = if con.is_empty() { 10.0 } else { 5.0 };
                draw.text(&nombre, [x + 8.0, fy + una], if f.apagado { 0xFF90_9090 } else { 0xFFFF_FFFF }, true);
                draw.text(&con, [x + 8.0, fy + 16.0], 0xFFA0_A0B8, false);
                if !este.fija {
                    let [bx, by, bw, bh] = este.boton(i);
                    draw.fill([bx, by, bw, bh], 0xFF00_0000);
                    draw.fill([bx + 1.0, by + 1.0, bw - 2.0, bh - 2.0], if f.apagado { 0xFF70_3030 } else { 0xFF2E_7D32 });
                    let t = if f.apagado { &no } else { &si };
                    draw.text(t, [bx + (bw - draw.text_width(t)) / 2.0, by + 6.0], 0xFFFF_FFFF, true);
                }
                draw.fill([x + 4.0, fy + FILA - 1.0, w - 8.0, 1.0], 0x30FF_FFFF);
            }
            if este.tope() > 0.0 {
                let alto = (h * h / (h + este.tope())).max(12.0);
                draw.fill([x + w - 3.0, y + (h - alto) * este.baja / este.tope(), 2.0, alto], 0xC0FF_FFFF);
            }
        });
        if let Some(aviso) = &self.aviso {
            draw.fill([x, y + h - AVISO, w, AVISO], 0xFF30_0808);
            draw.text(&puro::que_quepa(aviso, w - 12.0, |t| draw.text_width(t)), [x + 6.0, y + h - 12.0], 0xFFFF_9090, true);
        }
    }

    /// Solo lo que empieza dentro: debajo están los botones.
    fn pulsar(&mut self, mouse: [f32; 2], button: i32) {
        self.dedo = (button == 0 && tactil::dentro(self.zona, mouse)).then_some((mouse, 0.0));
    }

    fn arrastrar(&mut self, delta: [f32; 2]) -> bool {
        let Some((_, movido)) = &mut self.dedo else { return false };
        *movido += delta[0].abs() + delta[1].abs();
        if *movido > TOQUE {
            self.mover(-delta[1]);
        }
        true
    }

    fn soltar(&mut self, host: &mut dyn ClientHost) -> bool {
        let Some((donde, movido)) = self.dedo.take() else { return false };
        if movido <= TOQUE {
            self.tocar(host, donde[1]);
        }
        true
    }
}

fn es_mia(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(YO)
}

pub fn montar(host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {
    if !es_mia(host) {
        return;
    }
    let [_, _, w, h] = event.screen.rect;
    let ancho = (w - 24.0).min(360.0);
    let x = ((w - ancho) / 2.0).floor();
    if conversor::es_esta() {
        event.widgets.add_widget(Box::new(conversor::panel([x, 31.0, ancho, h - 36.0])));
        return;
    }
    let zona = [x, ARRIBA, ancho, (h - ARRIBA - ABAJO).max(FILA)];
    let lista = Lista { zona, filas: filas(host, &[]), baja: 0.0, dedo: None, fija: de_otro(host), aviso: None };
    let zona = [x, 31.0, ancho, h - 36.0];
    event.widgets.add_widget(Box::new(Raiz { zona, lista, abajo: Default::default(), dedo_en: Vista::Lista }));
}

/// Al cerrarse, también con Escape o atrás.
pub fn cerrar(host: &dyn ClientHost, de_puente: bool) {
    if de_puente {
        conversor::cerrar();
        jugador::cerrar();
        conectar::cerrar();
        teclas::cerrar();
        DESDE_LISTA.store(false, Ordering::Relaxed);
    }
    if de_puente && CAMBIOS_AQUI.swap(false, Ordering::Relaxed) && host.local_player().is_some() && nucleo::listo() {
        CAMBIOS.store(true, Ordering::Relaxed);
    }
}
