//! Lo fuerte que es un material, según las herramientas que su propio mod ya hace con él. Sin el juego.
use serde_json::{Value, json};

/// De peor a mejor, con los nombres del juego (`incorrect_for_<nivel>_tool`).
pub const NIVELES: [&str; 5] = ["wooden", "stone", "iron", "diamond", "netherite"];

/// Con qué clase de herramienta se mira cada cosa, la mejor primero, y el daño que cada una suma
/// de más al del material (como en el juego: el pico 1, la espada 3; las demás no son fijas).
pub const CLASES: [(&str, Option<f64>); 5] =
    [("minecraft:pickaxes", Some(1.0)), ("minecraft:swords", Some(3.0)), ("minecraft:axes", None), ("minecraft:shovels", None), ("minecraft:hoes", None)];

/// Una herramienta que se repara con el material.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Herramienta {
    pub id: String,
    /// Índice en [`CLASES`].
    pub clase: usize,
    pub durabilidad: i64,
    pub velocidad: Option<f64>,
    pub dano: Option<f64>,
    /// Índice en [`NIVELES`].
    pub nivel: Option<usize>,
}

/// La velocidad de picar: la mayor de sus reglas (la espada pica telarañas a 15, no cuenta).
pub fn velocidad(clase: usize, tool: &Value) -> Option<f64> {
    if clase == 1 {
        return None;
    }
    tool["rules"].as_array()?.iter().filter_map(|r| r["speed"].as_f64()).filter(|v| v.is_finite() && *v > 0.0).reduce(f64::max)
}

/// La etiqueta de lo que no puede picar, sin `#`.
pub fn lo_que_no_pica(tool: &Value) -> Option<&str> {
    let reglas = tool["rules"].as_array()?;
    let no = |r: &&Value| matches!(&r["correct_for_drops"], Value::Bool(false)) || r["correct_for_drops"].as_i64() == Some(0);
    reglas.iter().find(no)?["blocks"].as_str()?.strip_prefix('#')
}

/// El daño del material: el de la herramienta menos el que pone su clase.
pub fn dano(clase: usize, atributos: &Value) -> Option<f64> {
    let base = CLASES[clase].1?;
    let lista = atributos.as_array().or_else(|| atributos["modifiers"].as_array())?;
    let es = |m: &&Value| m["type"] == "minecraft:attack_damage" && m["id"] == "minecraft:base_attack_damage";
    lista.iter().find(es)?["amount"].as_f64().map(|d| d - base).filter(|d| (0.0..=1000.0).contains(d))
}

/// Junta lo que dicen sus herramientas: cada dato, de la mejor clase que lo tenga. Sin alguna que
/// pique no hay nada que decir: no se inventa.
pub fn juntar(mut todas: Vec<Herramienta>) -> Option<Value> {
    todas.retain(|h| h.durabilidad > 0);
    todas.sort_by(|a, b| (a.clase, a.durabilidad, &a.id).cmp(&(b.clase, b.durabilidad, &b.id)));
    let velocidad = todas.iter().find_map(|h| h.velocidad)?;
    let nivel = todas.iter().filter(|h| h.velocidad.is_some()).find_map(|h| h.nivel)?;
    let redondo = |v: f64| (v * 100.0).round() / 100.0;
    Some(json!({
        "durabilidad": todas[0].durabilidad,
        "velocidad": redondo(velocidad),
        "dano": redondo(todas.iter().find_map(|h| h.dano).unwrap_or(0.0)),
        "nivel": NIVELES[nivel],
        "de": todas.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(),
    }))
}

/// El nombre que se enseña si el mod no dice otro: `void_steel` → `Void Steel`.
pub fn nombre(id: &str) -> String {
    let una = |p: &str| p.chars().take(1).flat_map(char::to_uppercase).chain(p.chars().skip(1)).collect::<String>();
    id.split(['_', '/']).filter(|p| !p.is_empty()).map(una).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn pico() -> Value {
        json!({"rules": [
            {"blocks": "#minecraft:incorrect_for_diamond_tool", "correct_for_drops": 0},
            {"blocks": "#minecraft:mineable/pickaxe", "correct_for_drops": 1, "speed": 7.0}]})
    }

    #[test]
    fn se_lee_un_pico() {
        assert_eq!(velocidad(0, &pico()), Some(7.0));
        assert_eq!(velocidad(1, &pico()), None);
        assert_eq!(lo_que_no_pica(&pico()), Some("minecraft:incorrect_for_diamond_tool"));
        let a = json!([{"type": "minecraft:attack_damage", "id": "minecraft:base_attack_damage", "amount": 3.5}]);
        assert_eq!((dano(0, &a), dano(1, &a), dano(2, &a)), (Some(2.5), Some(0.5), None));
        assert_eq!(dano(0, &json!([{"type": "minecraft:attack_damage", "id": "otro:mas", "amount": 9}])), None);
    }

    #[test]
    fn cada_dato_de_la_mejor_herramienta() {
        let h = |id: &str, clase, durabilidad, velocidad, dano, nivel| Herramienta { id: id.into(), clase, durabilidad, velocidad, dano, nivel };
        let v = juntar(vec![h("m:espada", 1, 90, None, Some(4.0), None), h("m:hacha", 2, 80, Some(5.0), None, Some(2))]).unwrap();
        assert_eq!((v["durabilidad"].as_i64(), v["velocidad"].as_f64(), v["dano"].as_f64(), v["nivel"].as_str()), (Some(90), Some(5.0), Some(4.0), Some("iron")));
        // Solo una espada, o nada: no se sabe cómo pica.
        assert_eq!(juntar(vec![h("m:espada", 1, 90, None, Some(4.0), None)]), None);
        assert_eq!(juntar(vec![]), None);
        assert_eq!(juntar(vec![h("m:pico", 0, 0, Some(5.0), None, Some(2))]), None);
    }

    #[test]
    fn el_nombre() {
        assert_eq!(nombre("void_steel"), "Void Steel");
        assert_eq!(nombre("ñu"), "Ñu");
    }
}
