//! Cuánto cambiar por cuánto. Cada cosa tiene un valor en puntos (un carbón son 128): los objetos,
//! por lo que cuesta fabricarlos; lo demás, por lo que cuesta conseguirlo. Son sugerencias: nada
//! de esto cambia una regla que ya existe.
use super::puro::{self, Receta, Regla, Vueltas};
use crate::auto::puro::Proceso;
use crate::menu::puro::PASOS;
use std::collections::{BTreeMap, BTreeSet};

/// Lo que se sabe del valor de las cosas.
#[derive(Default)]
pub struct Tabla {
    /// `objeto:id` o `fluido:id`.
    cosas: BTreeMap<String, Valor>,
    /// Solo con mesa y horno: de aquí sale el del metal fundido.
    objetos: BTreeMap<String, i64>,
}

/// Lo que no se fabrica. Lo demás sale de las recetas, también lo de otros mods.
const BASE: &[(i64, &str)] = &[
    (1, "cobblestone stone cobbled_deepslate deepslate dirt sand red_sand netherrack end_stone granite diorite andesite tuff calcite basalt blackstone snowball ice"),
    (4, "gravel flint bamboo"),
    (8, "cactus"),
    (12, "string"),
    (16, "clay_ball melon_slice"),
    (24, "wheat kelp"),
    (32, "sugar_cane slime_ball amethyst_shard rotten_flesh egg"),
    (48, "feather soul_sand soul_soil"),
    (64, "obsidian redstone leather carrot potato ink_sac"),
    (85, "copper_ingot"),
    (128, "oak_log spruce_log birch_log jungle_log acacia_log dark_oak_log mangrove_log cherry_log pale_oak_log crimson_stem warped_stem coal charcoal apple spider_eye"),
    (144, "bone pumpkin"),
    (192, "gunpowder"),
    (256, "iron_ingot quartz lapis_lazuli prismarine_shard"),
    (384, "glowstone_dust"),
    (512, "prismarine_crystals"),
    (1024, "ender_pearl"),
    (1536, "blaze_rod"),
    (2048, "gold_ingot"),
    (8192, "diamond emerald"),
    (12_288, "netherite_scrap"),
    (131_072, "nether_star"),
];
const CARBON: f64 = 128.0;
const HIERRO: f64 = 256.0;
/// Lo que vale llenar del todo un bloque que guarda algo que nadie sabe cuánto cuesta.
const LLENO: f64 = 4.0 * CARBON;
/// Un cambio que pierde más que esto no se propone.
const PIERDE: f64 = 0.25;

/// Lo que vale cada cosa según las recetas de mesa y horno, y después según las máquinas.
/// `minerales`: menas, metal en bruto y sus lingotes.
pub fn tabla(recetas: &[Receta], crudos: &BTreeSet<String>, minerales: &BTreeSet<String>, procesos: &[Proceso]) -> Tabla {
    let objetos = objetos(recetas, crudos);
    let mut cosas: BTreeMap<String, Valor> = objetos.iter().map(|(o, v)| (format!("objeto:{o}"), justo(*v as f64))).collect();
    for o in minerales.iter().filter(|o| !objetos.contains_key(*o)) {
        cosas.insert(format!("objeto:{o}"), Valor { da: HIERRO, recibe: HIERRO, aprox: true });
    }
    cosas.extend(Cuentas::nuevas(&objetos, procesos).valores(minerales));
    Tabla { cosas, objetos }
}

fn objetos(recetas: &[Receta], crudos: &BTreeSet<String>) -> BTreeMap<String, i64> {
    let base = BASE.iter().flat_map(|(v, ids)| ids.split(' ').map(|id| (format!("minecraft:{id}"), *v))).collect();
    puro::completar_valores(&base, recetas, crudos)
}

/// Las máquinas pueden sacar mucho de poco. Para que ir y volver por ellas no gane:
/// 1. lo que se puede procesar cuesta, al comprarlo, al menos lo que sale de ello;
/// 2. nada se vende por más de lo que cuesta sacarlo, comprando lo que haga falta.
struct Cuentas<'a> {
    nombres: Vec<&'a str>,
    /// Lo que vale por sí mismo, si se sabe.
    vale: Vec<Option<f64>>,
    /// Lo que ya se sabía sin mirar las máquinas.
    conocido: Vec<bool>,
    procesos: Vec<(Vec<(Vec<usize>, f64)>, Vec<(usize, f64)>)>,
    /// Lo que ya se sabía de los líquidos.
    fluidos: Vec<Option<Valor>>,
    /// Lo que se supuso.
    aprox: Vec<bool>,
}

/// Una vuelta de máquinas que se multiplica sola no sube un precio sin fin.
const SUBE: f64 = 10_000.0;
const RONDAS: usize = 100;

fn envase(id: &str) -> Option<&'static str> {
    match puro::resto(id.strip_prefix("objeto:")?)? {
        "minecraft:bucket" => Some("objeto:minecraft:bucket"),
        "minecraft:glass_bottle" => Some("objeto:minecraft:glass_bottle"),
        _ => None,
    }
}

/// Hasta dónde puede llegar cada parte para que juntas no pasen de `cabe`: baja solo la que sobresale.
fn nivel(partes: &mut Vec<f64>, cabe: f64) -> f64 {
    partes.sort_by(f64::total_cmp);
    let (mut queda, n) = (cabe, partes.len());
    for (i, p) in partes.iter().enumerate() {
        let toca = queda / (n - i) as f64;
        if *p > toca {
            return toca;
        }
        queda -= p;
    }
    f64::INFINITY
}

impl<'a> Cuentas<'a> {
    fn nuevas(objetos: &BTreeMap<String, i64>, procesos: &'a [Proceso]) -> Cuentas<'a> {
        let mut ids: BTreeMap<&'a str, usize> = BTreeMap::new();
        for p in procesos {
            for id in p.entradas.iter().flat_map(|(o, _)| o).chain(p.salidas.iter().map(|(o, _)| o)) {
                for id in [Some(id.as_str()), envase(id)].into_iter().flatten() {
                    let n = ids.len();
                    ids.entry(id).or_insert(n);
                }
            }
        }
        let mut nombres = vec![""; ids.len()];
        for (id, i) in &ids {
            nombres[*i] = id;
        }
        let fluidos: Vec<Option<Valor>> = nombres.iter().map(|n| fluido(n.strip_prefix("fluido:")?, objetos)).collect();
        let vale: Vec<Option<f64>> = nombres.iter().zip(&fluidos).map(|(n, f)| f.map(|f| f.da).or_else(|| Some(*objetos.get(n.strip_prefix("objeto:")?)? as f64))).collect();
        let procesos = procesos
            .iter()
            .map(|p| {
                let entradas = p.entradas.iter().map(|(o, n)| (o.iter().map(|o| ids[o.as_str()]).collect(), *n)).collect();
                let mut salidas: Vec<(usize, f64)> = p.salidas.iter().map(|(o, n)| (ids[o.as_str()], *n)).collect();
                // El cubo o frasco vacío que queda, si la receta no lo dice ya.
                for (opciones, n) in &p.entradas {
                    let vacio = opciones.first().and_then(|o| envase(o)).and_then(|v| ids.get(v).copied());
                    if let Some(v) = vacio.filter(|v| opciones.iter().all(|o| envase(o).is_some()) && !p.salidas.iter().any(|(o, _)| ids[o.as_str()] == *v)) {
                        salidas.push((v, *n));
                    }
                }
                (entradas, salidas)
            })
            .collect();
        Cuentas { aprox: vec![false; nombres.len()], conocido: vale.iter().map(Option::is_some).collect(), nombres, vale, procesos, fluidos }
    }

    /// Lo que cuesta lo que entra, por lo más barato. `None` si de algo no se sabe.
    fn cuesta(&self, entradas: &[(Vec<usize>, f64)], precio: &[Option<f64>]) -> Option<f64> {
        let uno = |i: &usize| {
            let v = precio[*i]?;
            Some(v)
        };
        entradas.iter().map(|(o, n)| Some(o.iter().filter_map(uno).reduce(f64::min)? * n)).sum()
    }

    /// Pone precio a lo que solo sale de máquinas: lo que cuesta sacarlo, sin lo que ya pagan las
    /// otras cosas que salen con ello.
    fn completar(&mut self) {
        let sabido: Vec<bool> = self.vale.iter().map(Option::is_some).collect();
        for _ in 0..RONDAS {
            let mut igual = true;
            for (entradas, salidas) in &self.procesos {
                if salidas.iter().all(|(i, _)| sabido[*i]) {
                    continue;
                }
                let Some(cuesta) = self.cuesta(entradas, &self.vale) else { continue };
                let pagan: f64 = salidas.iter().filter(|(i, _)| sabido[*i]).filter_map(|(i, n)| Some(self.vale[*i]? * n)).sum();
                // Si lo demás ya lo paga casi todo, esto no dice cuánto vale.
                if cuesta - pagan <= cuesta * 0.05 {
                    continue;
                }
                let v = (cuesta - pagan) / salidas.iter().filter(|(i, _)| !sabido[*i]).map(|(_, n)| n).sum::<f64>();
                for (i, _) in salidas.iter().filter(|(i, _)| !sabido[*i]) {
                    if self.vale[*i].is_none_or(|x| v < x * (1.0 - 1e-9)) {
                        self.vale[*i] = Some(v);
                        igual = false;
                    }
                }
            }
            if igual {
                break;
            }
        }
    }

    /// Los minerales que nada explica cuentan como el hierro, y lo que se hace con ellos sale de ahí.
    fn suponer(&mut self, minerales: &BTreeSet<String>) {
        let antes: Vec<bool> = self.vale.iter().map(Option::is_some).collect();
        for (nombre, v) in self.nombres.iter().zip(&mut self.vale) {
            if v.is_none() && nombre.strip_prefix("objeto:").is_some_and(|o| minerales.contains(o)) {
                *v = Some(HIERRO);
            }
        }
        self.completar();
        self.aprox = self.vale.iter().zip(antes).map(|(v, antes)| v.is_some() && !antes).collect();
    }

    /// Lo que se compra vale al menos lo que sale de ello.
    fn subir(&self) -> Vec<Option<f64>> {
        let mut compra = self.vale.clone();
        for _ in 0..RONDAS {
            let mut igual = true;
            for (entradas, salidas) in &self.procesos {
                let [(opciones, n)] = entradas.as_slice() else { continue };
                let saca = salidas.iter().filter_map(|(i, m)| Some(compra[*i]? * m)).sum::<f64>() / n;
                for i in opciones.iter().filter(|_| saca > 0.0) {
                    let nuevo = saca.min(self.vale[*i].map_or(1e9, |v| v * SUBE));
                    if compra[*i].is_none_or(|x| nuevo > x * (1.0 + 1e-9)) {
                        compra[*i] = Some(nuevo);
                        igual = false;
                    }
                }
            }
            if igual {
                break;
            }
        }
        compra
    }

    /// Lo que cuesta sacar cada cosa comprando el resto: más caro no se vende.
    fn bajar(&self, compra: &[Option<f64>]) -> Vec<Option<f64>> {
        let mut sacar = compra.to_vec();
        // Lo que tras muchas rondas sigue bajando se multiplica solo: es gratis. Cada ronda de más deja
        // al menos una cosa a cero, así que se acaba.
        for ronda in 0..RONDAS + compra.len() {
            let mut igual = true;
            for (entradas, salidas) in &self.procesos {
                let Some(cuesta) = self.cuesta(entradas, &sacar) else { continue };
                let saca: f64 = salidas.iter().filter_map(|(i, n)| Some(sacar[*i]? * n)).sum();
                if saca > cuesta * (1.0 + 1e-9) {
                    let tope = nivel(&mut salidas.iter().filter_map(|(i, n)| Some(sacar[*i]? * n)).collect(), cuesta);
                    for (i, n) in salidas {
                        sacar[*i] = sacar[*i].map(|v| match v * n > tope {
                            true if ronda < RONDAS => tope / n,
                            true => 0.0,
                            false => v,
                        });
                    }
                    igual = false;
                }
            }
            if igual {
                break;
            }
        }
        sacar
    }

    fn valores(mut self, minerales: &BTreeSet<String>) -> BTreeMap<String, Valor> {
        self.completar();
        self.suponer(minerales);
        let compra = self.subir();
        let sacar = self.bajar(&compra);
        let mut sale = BTreeMap::new();
        for (i, nombre) in self.nombres.iter().enumerate() {
            let (Some(recibe), Some(cuesta)) = (compra[i], sacar[i]) else { continue };
            // Lo que solo sale de máquinas vale también por lo que se saca de ello.
            let da = if self.conocido[i] { self.vale[i].unwrap_or(recibe).min(cuesta) } else { cuesta };
            // Lo que una máquina multiplica sin fin no vale nada al venderlo.
            let da = if da < recibe / 10_000.0 { 0.0 } else { da };
            let recibe = recibe.max(self.fluidos[i].map_or(0.0, |f| f.recibe));
            sale.insert((*nombre).to_owned(), Valor { da, recibe, aprox: self.aprox[i] });
        }
        sale
    }
}

/// Puntos por unidad. Al darla puede valer menos que al recibirla: hay máquinas que la sacan más
/// barata de lo que se sabe aquí, y así ir y volver no gana.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Valor {
    pub da: f64,
    pub recibe: f64,
    /// Calculado a ojo por lo que cabe en el bloque.
    pub aprox: bool,
}

impl Valor {
    /// Lo que arde cuesta al menos lo que ahorra en carbón. `arde`: turnos en el horno.
    pub fn con_fuego(self, arde: i32) -> Valor {
        Valor { recibe: self.recibe.max(f64::from(arde) * CARBON / 1600.0), ..self }
    }
}

fn justo(v: f64) -> Valor {
    Valor { da: v, recibe: v, aprox: false }
}

fn fluido(id: &str, objetos: &BTreeMap<String, i64>) -> Option<Valor> {
    match id {
        // El agua no se acaba: gratis para dar.
        "minecraft:water" => return Some(Valor { da: 0.0, recibe: 0.001, aprox: false }),
        // Sale gratis de un goteo, pero un cubo arde como 12 carbones y medio.
        "minecraft:lava" => return Some(Valor { da: 0.064, recibe: 1.6, aprox: false }),
        _ => {}
    }
    // Metal fundido: 90 por lingote. Fundir la mena suele dar el doble, así que al darlo vale la mitad.
    let metal = id.split_once(':')?.1.strip_prefix("molten_")?;
    let (vale, unidad) = match metal {
        "diamond" | "emerald" => (*objetos.get(&format!("minecraft:{metal}"))?, 100.0),
        _ => {
            let lingote = format!("{metal}_ingot");
            let vale = objetos.get(&format!("minecraft:{lingote}")).or_else(|| objetos.iter().find(|(o, _)| o.split_once(':').is_some_and(|x| x.1 == lingote)).map(|x| x.1));
            (*vale?, 90.0)
        }
    };
    let v = vale as f64 / unidad;
    Some(Valor { da: v / 2.0, recibe: v, aprox: false })
}

fn conocido(id: &str, tabla: &Tabla) -> Option<Valor> {
    if let Some(v) = tabla.cosas.get(id) {
        return Some(*v);
    }
    if let Some(f) = id.strip_prefix("fluido:") {
        return fluido(f, &tabla.objetos);
    }
    // Según el generador, un carbón da de 16 000 a 100 000.
    (id == "puente:energia").then_some(Valor { da: CARBON / 100_000.0, recibe: CARBON / 16_000.0, aprox: false })
}

/// Lo que valen las cosas que ya cambia alguna regla con otra de valor conocido: el precio que puso
/// un mod, o el jugador, manda sobre el calculado a ojo.
pub fn por_reglas<'a>(reglas: impl IntoIterator<Item = &'a Regla>, tabla: &Tabla) -> BTreeMap<String, Valor> {
    let cambios: Vec<(&str, &str, f64)> = reglas.into_iter().flat_map(Regla::cambios).collect();
    let mut sale: BTreeMap<String, Valor> = BTreeMap::new();
    loop {
        let antes = sale.len();
        for (de, a, r) in &cambios {
            let vale = |id: &str| conocido(id, tabla).or_else(|| sale.get(id).copied());
            let nuevo = match (vale(de), vale(a)) {
                (Some(v), None) if v.da > 0.0 => (*a, v.da / r),
                (None, Some(v)) => (*de, v.recibe * r),
                _ => continue,
            };
            sale.insert(nuevo.0.to_owned(), justo(nuevo.1));
        }
        if sale.len() == antes {
            return sale;
        }
    }
}

/// `max`: lo que cabe de eso en su bloque, si se sabe.
pub fn valor(id: &str, max: Option<i64>, tabla: &Tabla, reglas: &BTreeMap<String, Valor>) -> Option<Valor> {
    conocido(id, tabla).or_else(|| reglas.get(id).copied()).or_else(|| {
        if id.starts_with("objeto:") || id.starts_with("fluido:") {
            return None;
        }
        let v = LLENO / max.filter(|m| *m > 0)? as f64;
        // Sin saber cuánto cuesta de verdad, vender sale mal: así no se compra nada caro con calor gratis.
        Some(Valor { da: v / 4.0, recibe: v, aprox: true })
    })
}

/// El cambio más redondo que no regala nada: cuánto gasta y cuánto da. `topes`: lo más de cada lado
/// que tiene sentido mover de una vez.
pub fn lote(da: f64, recibe: f64, topes: [i64; 2]) -> Option<[i64; 2]> {
    let razon = da / recibe;
    if !(razon.is_finite() && razon > 0.0) {
        return None;
    }
    let mut mejor: Option<(f64, [i64; 2])> = None;
    for (i, g) in PASOS.iter().enumerate().take_while(|(_, g)| **g <= topes[0]) {
        for (j, d) in PASOS.iter().enumerate().take_while(|(_, d)| **d <= topes[1]) {
            let pierde = 1.0 - *d as f64 / (*g as f64 * razon);
            if !(-1e-9..=PIERDE).contains(&pierde) {
                continue;
            }
            // Un número sencillo compensa perder un poquito.
            let peso = pierde * 100.0 + 0.7 * (i + j) as f64;
            if mejor.is_none_or(|(p, _)| peso < p) {
                mejor = Some((peso, [*g, *d]));
            }
        }
    }
    mejor.map(|(_, l)| l)
}

/// Algo que hay, o que cabe, en uno de los lados.
#[derive(Clone, Debug)]
pub struct Cosa {
    pub id: String,
    pub hay: i64,
    pub valor: Option<Valor>,
    pub tope: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sugerencia {
    pub de: String,
    pub a: String,
    pub da: [i64; 2],
    pub aprox: bool,
}

/// Todas las que se pueden proponer, la más interesante primero: unir mecánicas antes que cambiar
/// objetos, y mods distintos antes que el mismo.
pub fn sugerir(dan: &[Cosa], reciben: &[Cosa]) -> Vec<Sugerencia> {
    let clase = |id: &str| match id {
        _ if id.starts_with("objeto:") => 2,
        _ if id.starts_with("fluido:") || id == "puente:energia" => 1,
        _ => 0,
    };
    let mod_de = crate::menu::puro::mod_de;
    let mut salen = Vec::new();
    for x in dan.iter().filter(|x| x.hay > 0) {
        for y in reciben.iter().filter(|y| y.id != x.id) {
            let (Some(vx), Some(vy)) = (x.valor, y.valor) else { continue };
            let Some(da) = lote(vx.da, vy.recibe, [x.tope, y.tope]) else { continue };
            let peso = 4 * clase(&y.id) + 2 * clase(&x.id) + 3 * i32::from(mod_de(&x.id) == mod_de(&y.id)) + i32::from(y.hay == 0);
            salen.push((peso, Sugerencia { de: x.id.clone(), a: y.id.clone(), da, aprox: vx.aprox || vy.aprox }));
        }
    }
    salen.sort_by_key(|(p, _)| *p);
    salen.into_iter().map(|(_, s)| s).collect()
}

/// Si se puede añadir a lo que ya funciona.
pub struct Cabe<'a>(Vec<(&'a str, &'a str)>, Vueltas);

impl<'a> Cabe<'a> {
    pub fn con(reglas: impl IntoIterator<Item = &'a Regla>) -> Cabe<'a> {
        let (mut pares, mut vueltas) = (Vec::new(), Vueltas::default());
        for r in reglas {
            pares.extend(r.conversion().map(|c| (c.de.as_str(), c.a.as_str())));
            let _ = vueltas.admitir(r);
        }
        Cabe(pares, vueltas)
    }

    pub fn cabe(&self, s: &Sugerencia) -> bool {
        !self.0.contains(&(&s.de, &s.a)) && !self.1.gana(&s.de, &s.a, s.da[1] as f64 / s.da[0] as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receta(entradas: &[(&str, i64)], salida: &str, cantidad: i64) -> Receta {
        Receta { entradas: entradas.iter().map(|(o, n)| ([(*o).to_owned()].into(), *n)).collect(), salida: salida.to_owned(), cantidad }
    }

    fn tabla() -> Tabla {
        super::tabla(&[receta(&[("minecraft:iron_ingot", 9)], "minecraft:iron_block", 1), receta(&[("minecraft:iron_ingot", 1), ("minecraft:coal", 1)], "otro:acero_ingot", 1)], &BTreeSet::new(), &BTreeSet::new(), &[])
    }

    fn cosa(id: &str, hay: i64, max: Option<i64>, tope: i64) -> Cosa {
        Cosa { id: id.to_owned(), hay, valor: valor(id, max, &tabla(), &BTreeMap::new()), tope }
    }

    fn regla(t: &str) -> Regla {
        puro::leer_regla(&puro::escribir_convierte(t).unwrap()).unwrap()
    }

    #[test]
    fn lotes_redondos_que_no_regalan() {
        assert_eq!(lote(128.0, 8192.0, [64, 64]), Some([64, 1]));
        assert_eq!(lote(8192.0, 256.0, [64, 64]), Some([1, 32]));
        assert_eq!(lote(5.0, 5.0, [64, 64]), Some([1, 1]));
        assert_eq!(lote(2304.0, 8192.0, [64, 64]), Some([4, 1]));
        // Ni un montón entero llega, o se perdería casi todo: no se propone.
        assert_eq!(lote(1.0, 8192.0, [64, 64]), None);
        assert_eq!(lote(8192.0, 1.0, [64, 64]), None);
        assert_eq!(lote(0.0, 1.0, [64, 64]), None);
        assert_eq!(lote(1.0, 0.0, [64, 64]), None);
        for (a, b) in [(3.0, 7.0), (85.0, 256.0), (0.064, 5.12), (0.00128, 128.0), (1536.0, 384.0)] {
            let [g, d] = lote(a, b, [100_000, 1000]).unwrap();
            let (gasta, sale) = (g as f64 * a, d as f64 * b);
            assert!(sale <= gasta * (1.0 + 1e-9) && sale >= gasta * (1.0 - PIERDE), "{a} {b}: {g} {d}");
        }
    }

    #[test]
    fn valores_de_cada_cosa() {
        let t = tabla();
        assert_eq!((t.objetos["minecraft:iron_block"], t.objetos["otro:acero_ingot"]), (9 * 256, 256 + 128));
        let v = |id: &str, max| valor(id, max, &t, &BTreeMap::new());
        assert_eq!(v("fluido:x:molten_iron", None).unwrap().recibe, 256.0 / 90.0);
        assert_eq!(v("fluido:x:molten_acero", None).unwrap().recibe, 384.0 / 90.0);
        assert!(v("fluido:x:rara", None).is_none() && v("objeto:x:raro", None).is_none() && v("m:mana", None).is_none());
        assert!(v("m:mana", Some(100)).unwrap().aprox && !v("objeto:minecraft:coal", None).unwrap().aprox);
        assert!(lote(v("fluido:minecraft:water", None).unwrap().da, 1.0, [1000, 1000]).is_none());
    }

    #[test]
    fn lo_que_arde_no_sale_barato() {
        // Con un carbón no se compra leña que dé más de un carbón.
        let t = tabla();
        let v = |id: &str, arde| valor(id, None, &t, &BTreeMap::new()).unwrap().con_fuego(arde);
        assert_eq!(v("objeto:minecraft:bamboo", 50).recibe, 4.0);
        assert_eq!(v("objeto:minecraft:cobblestone", 1600), Valor { da: 1.0, recibe: 128.0, aprox: false });
        assert!(t.objetos["minecraft:oak_log"] >= t.objetos["minecraft:charcoal"]);
        let lava = v("fluido:minecraft:lava", 0);
        assert!(lava.recibe * 1000.0 >= 20_000.0 / 1600.0 * CARBON && lava.da < lava.recibe);
    }

    #[test]
    fn el_precio_de_las_reglas_manda() {
        let t = tabla();
        // Un carbón da 4 de maná, y 2 de maná dan 1 de alma: 32 y 64 puntos.
        let r = [regla("m:mana n:alma 2 1"), regla("objeto:minecraft:coal m:mana 1 4")];
        let v = por_reglas(&r, &t);
        assert_eq!((v["m:mana"], v["n:alma"]), (justo(32.0), justo(64.0)));
        assert_eq!(valor("m:mana", Some(9), &t, &v), Some(justo(32.0)));
        assert_eq!(por_reglas(&[regla("m:mana objeto:minecraft:coal 4 1")], &t)["m:mana"], justo(32.0));
    }

    #[test]
    fn primero_lo_que_une_mecanicas() {
        let dan = [cosa("objeto:minecraft:coal", 9, None, 64), cosa("fluido:minecraft:lava", 1000, None, 1000), cosa("objeto:minecraft:iron_ingot", 0, None, 64)];
        let reciben = [cosa("objeto:minecraft:diamond", 0, None, 64), cosa("m:mana", 0, Some(100), 100), cosa("objeto:minecraft:coal", 1, None, 64)];
        let s = sugerir(&dan, &reciben);
        assert_eq!((s[0].de.as_str(), s[0].a.as_str(), s[0].da, s[0].aprox), ("fluido:minecraft:lava", "m:mana", [400, 5], true));
        assert_eq!((s[1].de.as_str(), s[1].a.as_str()), ("objeto:minecraft:coal", "m:mana"));
        // Ni una cosa por sí misma ni lo que detrás no hay.
        assert!(s.iter().all(|s| s.de != s.a && s.de != "objeto:minecraft:iron_ingot"));
    }

    #[test]
    fn no_se_propone_lo_que_ya_esta_ni_lo_que_da_vueltas() {
        let hay = [regla("objeto:minecraft:diamond objeto:minecraft:coal 1 80")];
        let cabe = Cabe::con(&hay);
        let s = |de: &str, a: &str, da| Sugerencia { de: format!("objeto:minecraft:{de}"), a: format!("objeto:minecraft:{a}"), da, aprox: false };
        assert!(!cabe.cabe(&s("diamond", "coal", [1, 64])));
        assert!(!cabe.cabe(&s("coal", "diamond", [64, 1])));
        assert!(cabe.cabe(&s("coal", "diamond", [100, 1])) && cabe.cabe(&s("coal", "iron_ingot", [2, 1])));
    }

    /// Todo lo que se sugiere, puesto a la vez y en los dos sentidos, sigue sin regalar nada.
    #[test]
    fn todas_juntas_no_ganan() {
        let ids = [("objeto:minecraft:coal", None, 64), ("objeto:minecraft:copper_ingot", None, 64), ("objeto:minecraft:iron_ingot", None, 64), ("objeto:minecraft:diamond", None, 64), ("fluido:minecraft:lava", None, 1000), ("fluido:x:molten_iron", None, 1000), ("puente:energia", Some(100_000), 100_000), ("m:mana", Some(100), 100)];
        let cosas: Vec<Cosa> = ids.iter().map(|(id, max, tope)| cosa(id, 50, *max, *tope)).collect();
        let s = sugerir(&cosas, &cosas);
        assert!(s.len() > 30, "{}", s.len());
        let mut vueltas = Vueltas::default();
        for s in s {
            vueltas.admitir(&regla(&format!("{} {} {} {}", s.de, s.a, s.da[0], s.da[1]))).unwrap();
        }
    }

    fn proceso(entran: &[(&str, f64)], salen: &[(&str, f64)]) -> Proceso {
        let id = |o: &str| if o.contains(":") { o.to_owned() } else { format!("objeto:minecraft:{o}") };
        Proceso { entradas: entran.iter().map(|(o, n)| (o.split('|').map(id).collect(), *n)).collect(), salidas: salen.iter().map(|(o, n)| (id(o), *n)).collect() }
    }

    fn con(procesos: &[Proceso]) -> impl Fn(&str) -> Valor + use<> {
        let minerales = ["x:zinc_bruto", "x:zinc_ingot", "x:suelto"].map(str::to_owned).into();
        let mesa = [receta(&[("minecraft:iron_ingot", 3)], "minecraft:bucket", 1)];
        let t = super::tabla(&mesa, &BTreeSet::new(), &minerales, procesos);
        move |o| conocido(&if o.contains(':') { o.to_owned() } else { format!("objeto:minecraft:{o}") }, &t).unwrap()
    }

    #[test]
    fn lo_que_se_procesa_cuesta_lo_que_saca() {
        // La arena roja da oro: comprarla cuesta ese oro, y el oro sigue valiendo lo mismo.
        let v = con(&[proceso(&[("red_sand", 1.0)], &[("gold_ingot", 0.01), ("objeto:x:rara", 0.5)]), proceso(&[("cobblestone", 1.0)], &[("red_sand", 1.0)])]);
        assert!((v("red_sand").recibe - 20.48).abs() < 0.01, "{:?}", v("red_sand"));
        assert_eq!((v("red_sand").da, v("cobblestone").recibe), (1.0, v("red_sand").recibe));
        assert_eq!(v("gold_ingot"), justo(2048.0));
    }

    #[test]
    fn precio_de_lo_que_solo_sale_de_maquinas() {
        let v = con(&[
            proceso(&[("iron_ingot", 1.0)], &[("objeto:x:placa", 1.0)]),
            proceso(&[("objeto:x:placa|gold_ingot", 2.0), ("fluido:minecraft:water", 1000.0)], &[("objeto:x:tubo", 4.0)]),
            proceso(&[("objeto:x:nadie_sabe", 1.0)], &[("diamond", 1.0)]),
        ]);
        assert_eq!((v("objeto:x:placa"), v("objeto:x:tubo")), (justo(256.0), justo(128.0)));
        assert_eq!(v("objeto:x:nadie_sabe").recibe, 8192.0);
        // Lo que no pasa por máquinas sigue ahí.
        assert_eq!(v("nether_star"), justo(131_072.0));
    }

    #[test]
    fn minerales_que_nadie_explica() {
        let v = con(&[
            proceso(&[("objeto:x:zinc_bruto", 1.0)], &[("objeto:x:zinc_ingot", 1.0)]),
            proceso(&[("copper_ingot", 1.0), ("objeto:x:zinc_ingot", 1.0)], &[("objeto:x:laton", 2.0)]),
            // Por suerte de algo barato: no dice cuánto vale.
            proceso(&[("cobblestone", 1.0)], &[("flint", 0.25), ("objeto:x:pepita", 0.1)]),
        ]);
        assert_eq!(v("objeto:x:laton"), Valor { da: 170.5, recibe: 170.5, aprox: true });
        assert_eq!(v("objeto:x:suelto"), Valor { da: 256.0, recibe: 256.0, aprox: true });
        assert_eq!(v("objeto:x:zinc_ingot").recibe, 256.0);
        assert!(!v("copper_ingot").aprox);
    }

    #[test]
    fn solo_baja_lo_que_regala() {
        // El hierro paga de sobra la pepita: el que regala es el diamante.
        let v = con(&[proceso(&[("iron_ingot", 1.0), ("coal", 1.0)], &[("diamond", 0.5), ("gold_ingot", 0.01)])]);
        assert_eq!(v("gold_ingot"), justo(2048.0));
        assert!((v("diamond").da - (384.0 - 20.48) * 2.0).abs() < 1e-6, "{:?}", v("diamond"));
        assert_eq!(nivel(&mut vec![5.0, 1.0, 9.0], 9.0), 4.0);
        assert_eq!(nivel(&mut vec![5.0, 1.0], 6.0), f64::INFINITY);
    }

    #[test]
    fn el_cubo_se_devuelve_una_vez() {
        let base = [proceso(&[("coal", 1.0), ("bucket", 1.0)], &[("water_bucket", 1.0)])];
        let vaciar = |salen: &[(&str, f64)]| {
            let v = con(&[base[0].clone(), proceso(&[("water_bucket", 1.0)], salen)]);
            (v("bucket"), v("objeto:x:hielo"))
        };
        // Dicho en la receta o no, da lo mismo.
        assert_eq!(vaciar(&[("objeto:x:hielo", 1.0), ("bucket", 1.0)]), vaciar(&[("objeto:x:hielo", 1.0)]));
        let (cubo, hielo) = vaciar(&[("objeto:x:hielo", 1.0)]);
        assert_eq!((cubo.da, hielo.da), (768.0, 128.0));
    }

    #[test]
    fn un_subproducto_no_se_lleva_todo_el_coste() {
        let v = con(&[proceso(&[("iron_ingot", 1.0)], &[("coal", 1.0), ("objeto:x:escoria", 2.0)])]);
        assert_eq!(v("objeto:x:escoria"), justo(64.0));
    }

    #[test]
    fn lo_que_se_multiplica_no_se_vende() {
        // Dos cosas juntas dan más de lo que cuestan: se vende por lo que cuesta sacarlo.
        let v = con(&[proceso(&[("coal", 1.0), ("cobblestone", 1.0)], &[("diamond", 1.0)])]);
        assert_eq!(v("diamond"), Valor { da: 129.0, recibe: 8192.0, aprox: false });
        // Uno da dos de lo mismo: gratis.
        let v = con(&[proceso(&[("diamond", 1.0), ("cobblestone", 1.0)], &[("diamond", 2.0)])]);
        assert!(v("diamond").da < 2.0 && v("diamond").recibe == 8192.0, "{:?}", v("diamond"));
        let v = con(&[proceso(&[("diamond", 1.0)], &[("diamond", 2.0)])]);
        assert_eq!(v("diamond").da, 0.0);
        assert!(v("diamond").recibe.is_finite());
    }

    /// Comprar lo que entra en cualquier máquina y vender lo que sale nunca gana.
    #[test]
    fn ninguna_maquina_gana() {
        let ids = ["coal", "iron_ingot", "gold_ingot", "diamond", "red_sand", "cobblestone", "redstone", "objeto:x:a", "objeto:x:b", "fluido:x:c", "fluido:minecraft:lava"];
        let mut n = 7u64;
        let mut azar = |tope: usize| {
            n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (n >> 33) as usize % tope
        };
        for _ in 0..200 {
            let procesos: Vec<Proceso> = (0..12)
                .map(|_| {
                    let mut lado = |m: usize| (0..=azar(m)).map(|_| (ids[azar(ids.len())], (1 + azar(5)) as f64)).collect::<Vec<_>>();
                    proceso(&lado(3), &lado(2))
                })
                .collect();
            // Hay un «coste de sacar» que ninguna máquina rebaja, por debajo del de compra y por
            // encima del de venta: con eso, ninguna cadena de máquinas gana, por larga que sea.
            let mut c = Cuentas::nuevas(&objetos(&[], &BTreeSet::new()), &procesos);
            c.completar();
            c.suponer(&BTreeSet::new());
            let compra = c.subir();
            let sacar = c.bajar(&compra);
            for (entradas, salidas) in &c.procesos {
                let Some(cuesta) = c.cuesta(entradas, &sacar) else { continue };
                let saca: f64 = salidas.iter().filter_map(|(i, n)| Some(sacar[*i]? * n)).sum();
                assert!(saca <= cuesta * (1.0 + 1e-6), "{procesos:?}: {cuesta} da {saca}");
            }
            let t = super::tabla(&[], &BTreeSet::new(), &BTreeSet::new(), &procesos);
            for (i, nombre) in c.nombres.iter().enumerate() {
                let (Some(sacar), Some(compra)) = (sacar[i], compra[i]) else { continue };
                let v = conocido(nombre, &t).unwrap();
                assert!(v.da <= sacar * (1.0 + 1e-9) && sacar <= compra * (1.0 + 1e-9) && compra <= v.recibe * (1.0 + 1e-9), "{nombre} {v:?}");
            }
        }
    }
}
