//! Cuánto cambiar por cuánto. Cada cosa tiene un valor en puntos (un carbón son 128): los objetos,
//! por lo que cuesta fabricarlos; lo demás, por lo que cuesta conseguirlo. Son sugerencias: nada
//! de esto cambia una regla que ya existe.
use super::puro::{self, Receta, Regla, Vueltas};
use crate::menu::puro::PASOS;
use std::collections::{BTreeMap, BTreeSet};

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
/// Lo que vale llenar del todo un bloque que guarda algo que nadie sabe cuánto cuesta.
const LLENO: f64 = 4.0 * CARBON;
/// Un cambio que pierde más que esto no se propone.
const PIERDE: f64 = 0.25;

pub fn objetos(recetas: &[Receta], crudos: &BTreeSet<String>) -> BTreeMap<String, i64> {
    let base = BASE.iter().flat_map(|(v, ids)| ids.split(' ').map(|id| (format!("minecraft:{id}"), *v))).collect();
    puro::completar_valores(&base, recetas, crudos)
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

fn conocido(id: &str, objetos: &BTreeMap<String, i64>) -> Option<Valor> {
    if let Some(o) = id.strip_prefix("objeto:") {
        return objetos.get(o).map(|v| justo(*v as f64));
    }
    if let Some(f) = id.strip_prefix("fluido:") {
        return fluido(f, objetos);
    }
    // Según el generador, un carbón da de 16 000 a 100 000.
    (id == "puente:energia").then_some(Valor { da: CARBON / 100_000.0, recibe: CARBON / 16_000.0, aprox: false })
}

/// Lo que valen las cosas que ya cambia alguna regla con otra de valor conocido: el precio que puso
/// un mod, o el jugador, manda sobre el calculado a ojo.
pub fn por_reglas<'a>(reglas: impl IntoIterator<Item = &'a Regla>, objetos: &BTreeMap<String, i64>) -> BTreeMap<String, Valor> {
    let cambios: Vec<(&str, &str, f64)> = reglas.into_iter().flat_map(Regla::cambios).collect();
    let mut sale: BTreeMap<String, Valor> = BTreeMap::new();
    loop {
        let antes = sale.len();
        for (de, a, r) in &cambios {
            let vale = |id: &str| conocido(id, objetos).or_else(|| sale.get(id).copied());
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
pub fn valor(id: &str, max: Option<i64>, objetos: &BTreeMap<String, i64>, reglas: &BTreeMap<String, Valor>) -> Option<Valor> {
    conocido(id, objetos).or_else(|| reglas.get(id).copied()).or_else(|| {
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

    fn tabla() -> BTreeMap<String, i64> {
        objetos(&[receta(&[("minecraft:iron_ingot", 9)], "minecraft:iron_block", 1), receta(&[("minecraft:iron_ingot", 1), ("minecraft:coal", 1)], "otro:acero_ingot", 1)], &BTreeSet::new())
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
        assert_eq!((t["minecraft:iron_block"], t["otro:acero_ingot"]), (9 * 256, 256 + 128));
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
        assert!(t["minecraft:oak_log"] >= t["minecraft:charcoal"]);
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
}
