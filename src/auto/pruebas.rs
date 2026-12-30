use super::*;

fn s(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|x| (*x).to_owned()).collect()
}

fn mesa(entrada: &str, n: usize, salida: &str, m: u32) -> Value {
    json!({"type": "minecraft:crafting_shapeless", "ingredients": vec![entrada; n], "result": {"id": salida, "count": m}})
}

fn horno(entrada: &str, salida: &str) -> Value {
    json!({"type": "minecraft:smelting", "ingredient": entrada, "result": {"id": salida}})
}

fn correr(objetos: &[&str], bloques: &[&str], etiquetas: &[(&str, &[&str])], recetas: &[Value], apagado: &Apagado) -> Resultado {
    let objetos = s(objetos);
    let bloques = s(bloques);
    let etiquetas: Etiquetas = etiquetas.iter().map(|(t, v)| ((*t).to_owned(), s(v))).collect();
    let crudas: BTreeMap<String, Value> = recetas.iter().enumerate().map(|(i, r)| (format!("r:{i:02}"), r.clone())).collect();
    let recetas: Vec<Receta> = recetas.iter().filter_map(leer_receta).collect();
    let ninguna = Etiquetas::new();
    let mundo = Mundo {
        objetos: &objetos,
        bloques: &bloques,
        etiquetas: &etiquetas,
        recetas: &recetas,
        crudas: &crudas,
        etiquetas_de_bloques: &ninguna,
        polvos: true,
    };
    analizar(&mundo, apagado)
}

fn puestas(r: &Resultado) -> Vec<(&str, &str)> {
    r.conexiones.iter().map(|c| (c.objeto.as_str(), c.etiqueta.as_str())).collect()
}

#[test]
fn nombres() {
    for (id, forma, mat) in [
        ("a:x_ingot", Forma::Lingote, "x"),
        ("a:ingot_x", Forma::Lingote, "x"),
        ("a:raw_x", Forma::Bruto, "x"),
        ("a:raw_x_block", Forma::BloqueBruto, "x"),
        ("a:block_of_x", Forma::Bloque, "x"),
        ("a:deepslate_x_ore", Forma::Mena, "x"),
        ("a:stripped_x_wood", Forma::Tronco, "x"),
        ("a:copper_golem_ingot", Forma::Lingote, "copper_golem"),
    ] {
        assert_eq!(proponer(id), Ok(Some((forma, mat.to_owned()))), "{id}");
    }
    for id in ["a:lead", "a:x_pressure_plate", "a:x_planks_slab", "a:ingot", "a:x_leash"] {
        assert_eq!(proponer(id), Ok(None), "{id}");
    }
    assert!(proponer("a:ore_x_nugget").is_err());
}

#[test]
fn familia_completa_por_recetas() {
    let objetos = ["a:t_ingot", "a:t_nugget", "a:t_block", "a:raw_t", "a:t_ore", "a:t_plate"];
    let recetas = [
        mesa("a:t_nugget", 9, "a:t_ingot", 1),
        mesa("a:t_ingot", 1, "a:t_nugget", 9),
        mesa("a:t_ingot", 9, "a:t_block", 1),
        mesa("a:t_block", 1, "a:t_ingot", 9),
        horno("a:raw_t", "a:t_ingot"),
        horno("a:t_ore", "a:t_ingot"),
        mesa("a:t_ingot", 2, "a:t_plate", 1),
    ];
    let r = correr(&objetos, &["a:t_block", "a:t_ore"], &[], &recetas, &Apagado::default());
    assert_eq!(r.conexiones.len(), 6, "{r:?}");
    assert!(r.descartados.is_empty(), "{r:?}");
    let archivos = archivos(&r);
    let de = |ruta: &str| archivos.iter().find(|(r, _)| r == ruta).map(|(_, v)| v.as_str()).unwrap_or_default().to_owned();
    assert!(de("tags/c:item/ingots").contains("#c:ingots/t"));
    assert!(de("tags/c:block/storage_blocks/t").contains("a:t_block"));
    assert!(de("tags/c:item/ores/t").contains("\"required\":false"));
    assert!(de("tags/c:block/ingots/t").is_empty());
}

#[test]
fn madera() {
    let recetas = [mesa("a:w_log", 1, "a:w_planks", 4)];
    let r = correr(&["a:w_log", "a:w_planks"], &["a:w_log", "a:w_planks"], &[], &recetas, &Apagado::default());
    assert_eq!(puestas(&r), [("a:w_log", "a:w_logs"), ("a:w_planks", "minecraft:planks")]);
    assert!(archivos(&r).iter().any(|(k, v)| k == "tags/minecraft:block/logs_that_burn" && v.contains("#a:w_logs")));
}

#[test]
fn el_nombre_solo_no_basta() {
    let objetos = ["a:copper_golem_ingot", "a:lead", "a:half_planks", "a:half_slab", "a:x_rod"];
    let recetas = [mesa("a:half_planks", 3, "a:half_slab", 6)];
    let r = correr(&objetos, &["a:half_planks"], &[], &recetas, &Apagado::default());
    assert!(r.conexiones.is_empty(), "{r:?}");
    assert_eq!(r.descartados.len(), 3, "{r:?}");
}

#[test]
fn bloque_de_cuatro_no_entra() {
    let recetas = [mesa("a:g_ingot", 4, "a:g_block", 1), mesa("a:g_block", 1, "a:g_ingot", 4), horno("a:raw_g", "a:g_ingot")];
    // Ni con una etiqueta antigua que lo declare.
    for etiquetas in [&[][..], &[("forge:storage_blocks/g", &["a:g_block"][..])][..]] {
        let r = correr(&["a:g_ingot", "a:g_block", "a:raw_g"], &["a:g_block"], etiquetas, &recetas, &Apagado::default());
        assert_eq!(puestas(&r), [("a:g_ingot", "c:ingots/g"), ("a:raw_g", "c:raw_materials/g")]);
        assert!(r.descartados.contains_key("a:g_block"), "{r:?}");
    }
}

#[test]
fn receta_ajena_con_la_etiqueta_tambien_cuenta() {
    // Otro mod hace 4 pepitas de la etiqueta → 1 lingote: etiquetar regalaría material.
    let recetas = [
        mesa("a:t_nugget", 9, "a:t_ingot", 1),
        mesa("a:t_ingot", 1, "a:t_nugget", 9),
        mesa("#c:nuggets/t", 4, "b:t_ingot", 1),
    ];
    let r = correr(&["a:t_ingot", "a:t_nugget", "b:t_ingot"], &[], &[("c:ingots/t", &["b:t_ingot"]), ("c:nuggets/t", &["b:t_nugget"])], &recetas, &Apagado::default());
    assert!(!puestas(&r).iter().any(|(o, _)| *o == "a:t_nugget"), "{r:?}");
}

#[test]
fn ganancias() {
    let base = [mesa("a:t_ingot", 9, "a:t_block", 1), mesa("a:t_block", 1, "a:t_ingot", 9)];
    for (objeto, bloque, extra) in [
        // Una mena que se fabrica con el lingote.
        ("a:t_ore", true, vec![mesa("a:t_ingot", 1, "a:t_ore", 1), horno("a:t_ore", "a:t_ingot")]),
        // Dos placas por lingote.
        ("a:t_plate", false, vec![mesa("a:t_ingot", 1, "a:t_plate", 2)]),
        // Tres varas por lingote.
        ("a:t_rod", false, vec![mesa("a:t_ingot", 1, "a:t_rod", 3)]),
    ] {
        let mut recetas = base.to_vec();
        recetas.extend(extra);
        let bloques: &[&str] = if bloque { &["a:t_block", "a:t_ore"] } else { &["a:t_block"] };
        let r = correr(&["a:t_ingot", "a:t_block", objeto], bloques, &[], &recetas, &Apagado::default());
        assert!(r.descartados.contains_key(objeto), "{objeto}: {r:?}");
    }
    // Dos varas por lingote es lo normal.
    let mut recetas = base.to_vec();
    recetas.push(mesa("a:t_ingot", 2, "a:t_rod", 4));
    let r = correr(&["a:t_ingot", "a:t_block", "a:t_rod"], &["a:t_block"], &[], &recetas, &Apagado::default());
    assert!(puestas(&r).contains(&("a:t_rod", "c:rods/t")), "{r:?}");
    let recetas = [mesa("a:w_log", 1, "a:w_planks", 8)];
    let r = correr(&["a:w_log", "a:w_planks"], &["a:w_log", "a:w_planks"], &[], &recetas, &Apagado::default());
    assert!(r.conexiones.is_empty(), "{r:?}");
}

#[test]
fn azar_condiciones_y_rotas_no_prueban() {
    let mut azar = horno("a:raw_t", "a:t_ingot");
    azar["result"]["chance"] = json!(0.5);
    let mut condicion = horno("a:raw_t", "a:t_ingot");
    condicion["neoforge:conditions"] = json!([]);
    let rota = json!({"type": "minecraft:smelting", "result": 3});
    let r = correr(&["a:raw_t", "a:t_ingot"], &[], &[], &[azar, condicion, rota], &Apagado::default());
    assert!(r.conexiones.is_empty());
}

#[test]
fn nunca_toca_minecraft_ni_lo_apagado() {
    let recetas = [horno("minecraft:raw_t", "a:t_ingot"), horno("a:raw_u", "a:u_ingot")];
    let objetos = ["minecraft:raw_t", "a:t_ingot", "a:raw_u", "a:u_ingot"];
    let r = correr(&objetos, &[], &[], &recetas, &Apagado::default());
    assert!(puestas(&r).iter().all(|(o, _)| o.starts_with("a:")));
    assert_eq!(r.conexiones.len(), 3);
    for apagado in [
        Apagado { mods: s(&["a"]), ..Apagado::default() },
        Apagado { etiquetas: s(&["c:ingots/u", "c:raw_materials/u", "c:ingots/t"]), ..Apagado::default() },
        Apagado { objetos: s(&["a:t_ingot", "a:u_ingot", "a:raw_u"]), ..Apagado::default() },
    ] {
        assert!(correr(&objetos, &[], &[], &recetas, &apagado).conexiones.is_empty(), "{apagado:?}");
    }
}

#[test]
fn etiquetas_apiladas_y_repetir_da_igual() {
    let archivos: BTreeMap<String, Vec<Vec<u8>>> = [
        ("c:ingots/t".to_owned(), vec![br#"{"values":["a:x"]}"#.to_vec(), br#"{"values":[{"id":"b:y","required":false}]}"#.to_vec()]),
        ("c:ingots".to_owned(), vec![br##"{"values":["#c:ingots/t","#c:ingots"]}"##.to_vec()]),
    ]
    .into();
    let e = resolver_etiquetas(&archivos);
    assert_eq!(e["c:ingots"], s(&["a:x", "b:y"]));
    // Lo ya etiquetado (por ejemplo, por una pasada anterior) no se vuelve a añadir.
    let recetas = [horno("a:raw_t", "a:t_ingot")];
    let r = correr(&["a:raw_t", "a:t_ingot"], &[], &[("c:ingots/t", &["a:t_ingot"]), ("c:raw_materials/t", &["a:raw_t"])], &recetas, &Apagado::default());
    assert!(r.conexiones.is_empty() && r.descartados.is_empty());
    assert_eq!(r.familias["t"].len(), 2);
}

#[test]
fn recetas_en_forma_comun() {
    let ajena = json!({"type": "m:press", "ingredients": [{"tag": "c:ingots/x", "count": 2}], "results": [{"id": "m:p", "count": 1, "chance": 0.25}]});
    let n = normalizar(&ajena).unwrap();
    assert_eq!(n["entradas"], json!([{"etiqueta": "c:ingots/x", "cantidad": 2}]));
    assert_eq!(n["salidas"][0]["probabilidad"], json!(0.25));
    assert_eq!(normalizar(&mesa("a:t", 9, "a:b", 1)).unwrap()["entradas"][0]["cantidad"], json!(9));
    assert!(normalizar(&json!({"type": "m:raro", "gives": 1})).is_none());
    assert_eq!(estacion("m:press", &s(&["m:press"])).unwrap().0, "m:press");
    assert!(estacion("m:nada", &s(&[])).is_none());
}

#[test]
fn polvo_por_material_conocido() {
    let objetos = ["a:t_ingot", "a:t_dust", "b:t_dust", "b:u_ingot", "a:dirty_dust_t"];
    let etiquetas: &[(&str, &[&str])] = &[("c:ingots/t", &["a:t_ingot"]), ("c:ingots/u", &["b:u_ingot"])];
    let r = correr(&objetos, &[], etiquetas, &[], &Apagado::default());
    assert_eq!(puestas(&r), [("a:t_dust", "c:dusts/t")]);
    assert!(r.conexiones[0].motivo.contains("material conocido"));
    // Dos polvos por lingote, o hecho solo de otra cosa: no.
    for receta in [
        json!({"type": "m:moler", "ingredients": ["#c:ingots/t"], "results": [{"id": "a:t_dust", "count": 2}]}),
        json!({"type": "m:moler", "input": {"item": "minecraft:sand"}, "output": "a:t_dust"}),
    ] {
        let r = correr(&objetos, &[], etiquetas, &[receta], &Apagado::default());
        assert!(puestas(&r).is_empty());
        assert!(r.descartados.contains_key("a:t_dust"));
    }
    // Dos de una mena sí vale.
    let mena = json!({"type": "m:moler", "ingredient": "#c:ores/t", "result": {"id": "a:t_dust", "count": 2}});
    let con_mena: &[(&str, &[&str])] = &[("c:ingots/t", &["a:t_ingot"]), ("c:ores/t", &["c:o"])];
    assert_eq!(puestas(&correr(&objetos, &[], con_mena, &[mena], &Apagado::default())).len(), 1);
}

#[test]
fn madres_que_faltan() {
    let etiquetas: &[(&str, &[&str])] =
        &[("c:ingots/t", &["a:x"]), ("c:ingots/u", &["a:y"]), ("c:ingots", &["a:y"]), ("c:otros/t", &["a:x"])];
    let r = correr(&["a:x", "a:y"], &[], etiquetas, &[], &Apagado::default());
    assert_eq!(r.padres, BTreeSet::from([("item", "c:ingots".to_owned(), "c:ingots/t".to_owned())]));
    assert!(archivos(&r).iter().any(|(ruta, t)| ruta == "tags/c:item/ingots" && t.contains("#c:ingots/t")));
}

fn triturar(m: &str, n: u32, extra: u32) -> Value {
    json!({"type": "maq:triturar", "ingredients": [format!("#c:raw_materials/{m}")], "processing_time": 400,
        "results": [{"id": format!("maq:molido_{m}"), "count": n}, {"id": "maq:resto", "count": extra, "chance": 0.5}]})
}

fn cocer(m: &str) -> Value {
    json!({"type": "minecraft:smelting", "ingredient": format!("maq:molido_{m}"), "experience": 0.1,
        "result": {"id": format!("o:{m}_ingot")}})
}

fn calcular_de(recetas: &[Value], objetos: &[&str]) -> (Vec<Calculada>, BTreeSet<String>) {
    let crudas: BTreeMap<String, Value> = recetas.iter().enumerate().map(|(i, r)| (format!("r:{i:02}"), r.clone())).collect();
    let mut etiquetas = Etiquetas::new();
    for m in ["a", "b", "c", "n"] {
        etiquetas.insert(format!("c:raw_materials/{m}"), s(&[&format!("o:raw_{m}")]));
        etiquetas.insert(format!("c:ingots/{m}"), s(&[&format!("o:{m}_ingot")]));
    }
    let objetos = s(objetos);
    Calculo { crudas: &crudas, objetos: &objetos, etiquetas: &etiquetas, preferencia: &[], apagado: &Apagado::default() }.calcular()
}

const OBJETOS: &[&str] = &["o:raw_n", "o:n_ingot", "maq:molido_n", "maq:resto"];

fn familia() -> Vec<Value> {
    ["a", "b", "c"].iter().flat_map(|m| [triturar(m, 1, if *m == "c" { 2 } else { 1 }), cocer(m)]).collect()
}

#[test]
fn familia_calcula_ida_y_vuelta() {
    let (hechas, _) = calcular_de(&familia(), OBJETOS);
    assert_eq!(hechas.len(), 2);
    let ida = hechas.iter().find(|c| c.receta["type"] == "maq:triturar").unwrap();
    assert_eq!(ida.receta["ingredients"], json!(["#c:raw_materials/n"]));
    // El resto es el mismo en los tres, pero uno da 2: se copia el menor.
    assert_eq!(ida.receta["results"], json!([{"id": "maq:molido_n", "count": 1}, {"id": "maq:resto", "count": 1, "chance": 0.5}]));
    let vuelta = hechas.iter().find(|c| c.receta["type"] == "minecraft:smelting").unwrap();
    assert_eq!(vuelta.receta["ingredient"], "maq:molido_n");
    assert_eq!(vuelta.receta["result"], json!({"id": "o:n_ingot"}));
}

#[test]
fn extras_que_no_son_de_todos() {
    let ida = |cambio: &dyn Fn(&mut Value)| {
        let mut r = familia();
        cambio(&mut r[4]["results"]); // el triturado de «c»
        let (hechas, _) = calcular_de(&r, OBJETOS);
        hechas.iter().find(|c| c.receta["type"] == "maq:triturar").unwrap().receta["results"].clone()
    };
    let solo = json!([{"id": "maq:molido_n", "count": 1}]);
    assert_eq!(ida(&|r| r[1]["chance"] = json!(0.25)), solo); // otro azar
    assert_eq!(ida(&|r| r[1]["id"] = json!("maq:otro")), solo); // otra cosa
    assert_eq!(ida(&|r| { r.as_array_mut().unwrap().pop(); }), solo); // uno no lo da
    assert_eq!(ida(&|r| r[1]["count"] = json!("dos")), solo); // no se entiende
    let doble = |r: &mut Value| { let x = r[1].clone(); r.as_array_mut().unwrap().push(x); };
    assert_eq!(ida(&doble), solo); // dos veces: no se sabe cuál
    // Sin «count» es uno, igual que los demás.
    let uno = ida(&|r| { r[1].as_object_mut().unwrap().remove("count"); });
    assert_eq!(uno, json!([{"id": "maq:molido_n", "count": 1}, {"id": "maq:resto", "count": 1, "chance": 0.5}]));
}

#[test]
fn familia_que_no_vale() {
    // Solo dos materiales.
    assert!(calcular_de(&familia()[..4], OBJETOS).0.is_empty());
    // Cantidades distintas.
    let mut r = familia();
    r[0] = triturar("a", 2, 1);
    let (hechas, notas) = calcular_de(&r, OBJETOS);
    assert!(hechas.is_empty() && notas.iter().any(|n| n.contains("no está de acuerdo")));
    // La salida no está registrada.
    assert!(calcular_de(&familia(), &["o:raw_n", "o:n_ingot"]).0.is_empty());
    // Ya hay receta, aunque lleve condiciones.
    let mut r = familia();
    r.push(json!({"type": "maq:triturar", "ingredients": ["o:raw_n"], "results": [], "neoforge:conditions": []}));
    assert!(calcular_de(&r, OBJETOS).0.is_empty());
    // Lo que entra se puede hacer con menos: daría de más.
    let mut r = familia();
    r.push(mesa("o:n_ingot", 1, "o:raw_n", 2));
    assert!(calcular_de(&r, OBJETOS).0.is_empty());
    // Lo que saldría ya se hace con más material: saldría más barato.
    let mut r: Vec<Value> = ["a", "b", "c"]
        .iter()
        .map(|m| json!({"type": "maq:prensar", "ingredients": [format!("#c:ingots/{m}")], "results": [{"id": format!("maq:placa_{m}")}]}))
        .collect();
    let objetos = ["o:n_ingot", "maq:placa_n"];
    assert_eq!(calcular_de(&r, &objetos).0.len(), 1);
    r.push(mesa("o:n_ingot", 2, "maq:placa_n", 1));
    let (hechas, notas) = calcular_de(&r, &objetos);
    assert!(hechas.is_empty() && notas.iter().any(|n| n.contains("más barato")), "{notas:?}");
}

#[test]
fn el_cortapiedras_cuenta_para_el_precio() {
    let v = json!({"type": "minecraft:stonecutting", "ingredient": "minecraft:copper_block", "result": {"id": "minecraft:cut_copper", "count": 4}});
    assert!(leer_receta(&v).is_none());
    let r = leer_coste(&v).unwrap();
    assert_eq!((r.salida.as_str(), r.cantidad), ("minecraft:cut_copper", 4));
}

#[test]
fn recetas_de_maquinas() {
    let p = |v: Value| leer_proceso(&v);
    let entra = |ids: &[&str], n: f64| (s(ids), n);
    let sale = |id: &str, n: f64| (id.to_owned(), n);
    let triturar = p(json!({"type": "m:crushing", "ingredients": ["#c:ores/tin"], "processing_time": 400,
        "results": [{"id": "m:tin", "count": 2}, {"id": "m:tin", "chance": 0.5}, {"id": "m:jugo", "amount": 250}]}))
    .unwrap();
    assert_eq!(triturar.entradas, [entra(&["#c:ores/tin"], 1.0)]);
    assert_eq!(triturar.salidas, [sale("objeto:m:tin", 2.0), sale("objeto:m:tin", 0.5), sale("fluido:m:jugo", 250.0)]);
    let mezcla = p(json!({"type": "m:mixing", "heat_requirement": "heated", "ingredients": [["m:a", "m:b"], {"tag": "c:x", "count": 3},
        {"type": "neoforge:single", "amount": 100, "fluid": "minecraft:lava"}], "result": "m:c"}))
    .unwrap();
    assert_eq!(mezcla.entradas, [entra(&["objeto:m:a", "objeto:m:b"], 1.0), entra(&["#c:x"], 3.0), entra(&["fluido:minecraft:lava"], 100.0)]);
    // La herramienta no se gasta.
    let lijar = p(json!({"type": "m:deploying", "ingredients": ["m:a", "#m:lijas"], "keep_held_item": true, "results": [{"id": "m:b"}]})).unwrap();
    assert_eq!(lijar.entradas.len(), 1);
    // Mesa grande, y las de siempre con sus opciones.
    let grande = p(json!({"type": "m:mechanical_crafting", "key": {"X": "m:a"}, "pattern": ["XX", " X"], "result": {"id": "m:b"}})).unwrap();
    assert_eq!(grande.entradas, [entra(&["objeto:m:a"], 3.0)]);
    assert_eq!(p(horno("m:a", "m:b")).unwrap().salidas, [sale("objeto:m:b", 1.0)]);
    // Gasta algo más, va por pesos o por pasos: no se adivina.
    for v in [
        json!({"type": "m:infusion", "ingredient": "m:a", "mana": 300, "result": "m:b"}),
        json!({"type": "m:infusion", "ingredient": "m:a", "aspects": {"ignis": 4}, "result": "m:b"}),
        json!({"type": "m:sorteo", "ingredient": "m:a", "results": [{"id": "m:b", "weight": 3}]}),
        json!({"type": "m:cadena", "ingredient": "m:a", "sequence": [{}], "results": [{"id": "m:b"}]}),
        json!({"type": "m:x", "ingredient": {"tag": "c:agua", "amount": 5}, "result": "m:b"}),
        json!({"type": "m:x", "neoforge:conditions": [], "ingredient": "m:a", "result": "m:b"}),
        json!({"type": "minecraft:crafting_transmute", "category": "misc", "input": "m:a", "material": "m:tinte", "result": "m:b"}),
        json!({"type": "m:x", "result": "m:b"}),
    ] {
        assert!(leer_proceso(&v).is_none(), "{v}");
    }
}
