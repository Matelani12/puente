use super::*;

fn s(x: &[&str]) -> BTreeSet<String> {
    x.iter().map(|x| (*x).to_owned()).collect()
}

/// Materiales a, b, c y n con lingote y polvo del mod `o`; aleaciones ab, bc, ac y an.
fn calcular(recetas: &[Value], objetos: &[&str]) -> (Vec<Calculada>, BTreeSet<String>) {
    calcular_con(recetas, objetos, &Apagado::default())
}

fn calcular_con(recetas: &[Value], objetos: &[&str], apagado: &Apagado) -> (Vec<Calculada>, BTreeSet<String>) {
    let crudas: BTreeMap<String, Value> = recetas.iter().enumerate().map(|(i, r)| (format!("r:{i:02}"), r.clone())).collect();
    let (mut etiquetas, mut todos) = (Etiquetas::new(), s(objetos));
    for m in ["a", "b", "c", "n", "ab", "bc", "ac", "an"] {
        for (c, f) in [("ingots", "ingot"), ("dusts", "dust")] {
            etiquetas.insert(format!("c:{c}/{m}"), s(&[&format!("o:{m}_{f}")]));
            todos.insert(format!("o:{m}_{f}"));
        }
    }
    todos.extend(["a", "b", "c"].iter().flat_map(|m| [format!("maq:placa_{m}"), format!("maq:viga_{m}")]));
    todos.extend(s(&["maq:molde", "maq:otro_molde", "minecraft:coal"]));
    Calculo { crudas: &crudas, objetos: &todos, etiquetas: &etiquetas, preferencia: &[], apagado }.calcular()
}

fn prensa(m: &str, molde: &str, n: u64) -> Value {
    json!({"type": "maq:prensa", "ingredients": [{"tag": format!("c:ingots/{m}")}, {"item": molde}], "time": 40, "group": m,
        "result": {"id": format!("maq:placa_{m}"), "count": n}})
}

fn prensas() -> Vec<Value> {
    ["a", "b", "c"].iter().map(|m| prensa(m, "maq:molde", 1)).collect()
}

#[test]
fn material_mas_molde() {
    let (hechas, notas) = calcular(&prensas(), &["maq:placa_n"]);
    assert_eq!(hechas.len(), 1, "{notas:?}");
    let mut esperada = prensa("n", "maq:molde", 1);
    esperada.as_object_mut().unwrap().remove("group");
    assert_eq!(hechas[0].receta, esperada);
    assert_eq!(hechas[0].id, "puente:calculada/maq_prensa/c_ingots_n__maq_molde");
    // Otra receta con el mismo lingote y otro molde no estorba; con el mismo, sí.
    let mut r = prensas();
    r.push(prensa("n", "maq:otro_molde", 1));
    assert_eq!(calcular(&r, &["maq:placa_n"]).0.len(), 1);
    r.push(json!({"type": "maq:prensa", "ingredients": ["maq:molde", ["o:n_ingot", "minecraft:coal"]], "result": "minecraft:coal", "neoforge:conditions": []}));
    assert!(calcular(&r, &["maq:placa_n"]).0.is_empty());
}

#[test]
fn familia_de_varias_que_no_vale() {
    assert!(calcular(&prensas()[..2], &["maq:placa_n"]).0.is_empty());
    let (hechas, notas) = calcular(&prensas(), &[]);
    assert!(hechas.is_empty() && notas.iter().any(|n| n.contains("no hay un objeto")), "{notas:?}");
    let mut r = prensas();
    r[0] = prensa("a", "maq:molde", 2);
    let (hechas, notas) = calcular(&r, &["maq:placa_n"]);
    assert!(hechas.is_empty() && notas.iter().any(|n| n.contains("no está de acuerdo")), "{notas:?}");
    // Hoy la placa cuesta 2 lingotes: con molde saldría más barata.
    let mut r = prensas();
    r.push(json!({"type": "minecraft:crafting_shapeless", "ingredients": ["o:n_ingot", "o:n_ingot"], "result": {"id": "maq:placa_n"}}));
    let (hechas, notas) = calcular(&r, &["maq:placa_n"]);
    assert!(hechas.is_empty() && notas.iter().any(|n| n.contains("más barato")), "{notas:?}");
    // El material también sale en un líquido: no se entiende, no se toca.
    let r: Vec<Value> = prensas()
        .into_iter()
        .zip(["a", "b", "c"])
        .map(|(mut v, m)| {
            v["ingredients"][1] = json!({"fluid": format!("maq:fundido_{m}"), "amount": 90});
            v["mold"] = json!("maq:molde");
            v
        })
        .collect();
    assert!(calcular(&r, &["maq:placa_n"]).0.is_empty());
    // «chance» 3 son tres placas, y lo que sale por un campo raro no es una entrada.
    let cambiar = |f: &dyn Fn(&mut Value, &str)| -> Vec<Value> {
        prensas().into_iter().zip(["a", "b", "c"]).map(|(mut v, m)| { f(&mut v, m); v }).collect()
    };
    assert!(calcular(&cambiar(&|v, _| v["result"]["chance"] = json!(3.0)), &["maq:placa_n"]).0.is_empty());
    assert!(calcular(&cambiar(&|v, m| v["secondary"] = json!({"tag": format!("c:dusts/{m}")})), &["maq:placa_n"]).0.is_empty());
    // Un molde apagado por el usuario, o su máquina.
    let apagado = Apagado { objetos: s(&["maq:molde"]), ..Apagado::default() };
    assert!(calcular_con(&prensas(), &["maq:placa_n"], &apagado).0.is_empty());
    let apagado = Apagado { mods: s(&["maq"]), ..Apagado::default() };
    assert!(calcular_con(&prensas(), &["maq:placa_n"], &apagado).0.is_empty());
}

#[test]
fn dos_entradas_que_cambian() {
    let r: Vec<Value> = ["a", "b", "c"]
        .iter()
        .map(|m| {
            json!({"type": "maq:soldar", "base": {"ingredient": {"tag": format!("c:ingots/{m}")}, "count": 2}, "addition": format!("#c:dusts/{m}"),
                "output": format!("maq:viga_{m}"), "experience": if *m == "b" { 0.1 } else { 0.5 }})
        })
        .collect();
    let (hechas, notas) = calcular(&r, &["maq:viga_n"]);
    assert_eq!(hechas.len(), 1, "{notas:?}");
    assert_eq!(
        hechas[0].receta,
        json!({"type": "maq:soldar", "base": {"ingredient": {"tag": "c:ingots/n"}, "count": 2}, "addition": "#c:dusts/n", "output": "maq:viga_n", "experience": 0.1})
    );
}

/// `x`+`y` → `xy`, con cuántos de cada uno, en la máquina que cuenta y en la que repite.
fn horno(x: &str, y: &str, n: u64) -> Value {
    json!({"type": "maq:aleador", "energy": 100, "result": {"item": format!("o:{x}{y}_ingot"), "count": n + 1},
        "inputs": [{"tag": format!("c:ingots/{x}"), "count": n}, {"item": format!("o:{y}_ingot"), "count": 1}]})
}

fn mezcla(x: &str, y: &str, n: u64) -> Value {
    let mut lista = vec![json!(format!("#c:ingots/{x}")); n as usize];
    lista.push(json!({"tag": format!("c:ingots/{y}")}));
    json!({"type": "mez:mezclar", "ingredients": lista, "results": [{"id": format!("o:{x}{y}_ingot"), "count": n + 1}]})
}

fn dos_maquinas() -> Vec<Value> {
    [("a", "b", 3), ("b", "c", 1), ("a", "c", 2)].iter().flat_map(|(x, y, n)| [horno(x, y, *n), mezcla(x, y, *n)]).collect()
}

#[test]
fn aleacion_de_una_maquina_a_otra() {
    let mut r = dos_maquinas();
    r.push(horno("a", "n", 2));
    let (hechas, notas) = calcular(&r, &[]);
    assert_eq!(hechas.len(), 1, "{notas:?}");
    assert_eq!(hechas[0].receta["ingredients"], json!(["#c:ingots/a", "#c:ingots/a", "#c:ingots/n"]));
    assert_eq!(hechas[0].receta["results"], json!([{"id": "o:an_ingot", "count": 3}]));
    // Y al revés: la que cuenta aprende de la que repite.
    let mut r = dos_maquinas();
    r.push(mezcla("a", "n", 3));
    let (hechas, notas) = calcular(&r, &[]);
    assert_eq!(hechas.len(), 1, "{notas:?}");
    let v = &hechas[0].receta;
    assert_eq!(v["inputs"], json!([{"tag": "c:ingots/a", "count": 3}, {"tag": "c:ingots/n", "count": 1}]));
    assert_eq!((&v["result"], &v["energy"]), (&json!({"item": "o:an_ingot", "count": 4}), &json!(100)));
}

#[test]
fn aleaciones_que_no_valen() {
    // Solo dos en común.
    let mut r = dos_maquinas()[..4].to_vec();
    r.push(horno("a", "n", 2));
    assert!(calcular(&r, &[]).0.is_empty());
    // Con lo mismo, una da más: no son iguales.
    let mut r = dos_maquinas();
    r.extend([horno("a", "n", 2), horno("c", "a", 1), mezcla("c", "a", 1)]);
    r[7]["result"] = json!({"item": "o:ac_ingot", "count": 9});
    r[8]["results"] = json!([{"id": "o:ac_ingot", "count": 2}]);
    assert!(calcular(&r, &[]).0.is_empty());
    // La energía cambia de una a otra: no se sabe cuál poner.
    let mut r = dos_maquinas();
    r[0]["energy"] = json!(500);
    r.push(mezcla("a", "n", 1));
    let (hechas, notas) = calcular(&r, &[]);
    assert!(hechas.is_empty() && notas.iter().any(|n| n.contains("de acuerdo")), "{notas:?}");
    // Más huecos de los que se ha visto usar a la máquina que repite.
    let mut r = dos_maquinas();
    r.push(horno("a", "n", 8));
    assert!(calcular(&r, &[]).0.is_empty());
    // Azar.
    let mut r = dos_maquinas();
    let mut v = horno("a", "n", 2);
    v["result"]["chance"] = json!(0.5);
    r.push(v);
    assert!(calcular(&r, &[]).0.is_empty());
    // Pide carbón en un envoltorio que no se conoce, o saca algo más: copiarla saldría más barata.
    for (campo, x) in [
        ("inputs", json!([{"tag": "c:ingots/a", "count": 2}, {"tag": "c:ingots/n"}, {"base_ingredient": {"item": "minecraft:coal"}}])),
        ("catalyst", json!("otro:cosa")),
        ("secondary", json!({"tag": "c:dusts/a"})),
    ] {
        let mut r = dos_maquinas();
        let mut v = horno("a", "n", 2);
        v[campo] = x;
        r.push(v);
        assert!(calcular(&r, &[]).0.is_empty(), "{campo}");
    }
    // El lingote que sale ya se multiplica en la mesa.
    let mut r = dos_maquinas();
    r.push(horno("a", "n", 2));
    r.push(json!({"type": "minecraft:crafting_shapeless", "ingredients": ["o:an_ingot"], "result": {"id": "o:an_dust", "count": 2}}));
    assert!(calcular(&r, &[]).0.is_empty());
}
