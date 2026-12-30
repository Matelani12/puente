use super::*;

fn regla(v: Value) -> Regla {
    leer_regla(&v).unwrap()
}
fn sin(_: &str, _: &str) -> Option<i64> {
    None
}

#[test]
fn formas() {
    let c = leer_cantidad(RECURSO, &json!({"nombre": "Maná", "donde": "jugador", "servicio": "a:b"})).unwrap();
    assert!(c.recurso && c.donde == Donde::Jugador);
    assert_eq!(leer_cantidad(RECURSO, &json!({"nombre": "P", "servicio": "a:b"})).unwrap().donde, Donde::Lugar);
    assert_eq!(leer_cantidad(ESTADO_LUGAR, &json!({"nombre": "T", "servicio": "a:b"})).unwrap().donde, Donde::Lugar);
    for (f, v) in [
        (VALOR_JUGADOR, json!({"nombre": "x", "servicio": "a:b", "donde": "lugar"})),
        (ESTADO_LUGAR, json!({"nombre": "x", "servicio": "a:b", "donde": "jugador"})),
        (RECURSO, json!({"nombre": "x"})),
        (RECURSO, json!({"servicio": "a:b"})),
        (SUCESO, json!({"nombre": "x", "servicio": "a:b"})),
    ] {
        assert!(leer_cantidad(f, &v).is_err(), "{f} {v}");
    }
}

#[test]
fn un_mod_no_puede_mentir_a_su_favor() {
    assert_eq!(leer_sumado(&json!({"sumado": 3}), 5), Ok(3));
    assert_eq!(leer_sumado(&json!({"sumado": 0}), -5), Ok(0));
    assert_eq!(leer_sumado(&json!({"sumado": -5}), -5), Ok(-5));
    for (n, pedido) in [(6, 5), (-1, 5), (1, -5), (-6, -5)] {
        assert!(leer_sumado(&json!({"sumado": n}), pedido).is_err());
    }
    assert!(leer_sumado(&json!({}), 5).is_err());
    assert_eq!(leer_respuesta(&json!({"cantidad": 4, "max": 9})), Ok(Some((4, Some(9)))));
    assert_eq!(leer_respuesta(&json!({"cantidad": null})), Ok(None));
    assert!(leer_respuesta(&json!({})).is_err() && leer_respuesta(&json!({"cantidad": 1.5})).is_err());
}

#[test]
fn leer_reglas() {
    let r = regla(json!({
        "nota": "x", "al_ocurrir": "m:s", "si": {"elemento": ["fuego", "la*"], "fuerza": {"min": 2}}, "entre": {"c:t": [10, null]},
        "paga": {"m:mana": 5}, "suma": {"c:t": {"campo": "fuerza", "por": 0.5}}, "efectos": {"minecraft:speed": {"segundos": 5}}
    }));
    let Regla::Reaccion(r) = &r else { panic!() };
    let cumple = |v: Value| r.si.iter().all(|c| c.cumple(&v));
    assert!(cumple(json!({"elemento": "lava", "fuerza": 2})));
    assert!(cumple(json!({"elemento": "fuego", "fuerza": 9.5})));
    assert!(!cumple(json!({"elemento": "fuegos", "fuerza": 9})));
    assert!(!cumple(json!({"elemento": "fuego", "fuerza": 1})));
    assert!(!cumple(json!({"elemento": "fuego"})));
    for mal in [
        json!({}),
        json!({"al_ocurrir": "m:s"}),
        json!({"al_ocurrir": "sin_dueno", "suma": {"a:b": 1}}),
        json!({"al_ocurrir": "m:s", "cada_segundos": 1, "suma": {"a:b": 1}}),
        json!({"al_ocurrir": "m:s", "sumar": {"a:b": 1}}),
        json!({"al_ocurrir": "m:s", "suma": {"a:b": 0}}),
        json!({"al_ocurrir": "m:s", "suma": {"a:b": 1.5}}),
        json!({"al_ocurrir": "m:s", "suma": {"a:b": 2_000_000_000}}),
        json!({"al_ocurrir": "m:s", "paga": {"a:b": -1}}),
        json!({"al_ocurrir": "m:s", "entre": {"a:b": [null, null]}, "suma": {"a:b": 1}}),
        json!({"cada_segundos": 0, "suma": {"a:b": 1}}),
        json!({"convierte": "a:b", "en": "a:b", "da": [1, 1]}),
        json!({"convierte": "a:b", "en": "a:c", "da": [0, 1]}),
        json!({"convierte": "a:b", "en": "a:c", "da": [1]}),
        json!([1]),
    ] {
        assert!(leer_regla(&mal).is_err(), "{mal}");
    }
}

#[test]
fn leer_archivos() {
    let una = r#"{"al_ocurrir":"m:s","suma":{"a:b":1}}"#;
    assert_eq!(leer_archivo(una).unwrap().0.len(), 1);
    assert_eq!(leer_archivo(&format!("[{una},{una}]")).unwrap().0.len(), 2);
    // Una regla mala no tira a las demás.
    let (reglas, apagar) = leer_archivo(&format!(r#"{{"reglas":[{una},{{}}],"apagar":["x:y"]}}"#)).unwrap();
    assert!(reglas[0].is_ok() && reglas[1].is_err() && apagar == ["x:y"]);
    for mal in ["", "3", r#"{"reglas":3}"#, r#"{"reglas":[],"apaga":[]}"#, r#"{"apagar":[1]}"#] {
        assert!(leer_archivo(mal).is_err(), "{mal}");
    }
}

#[test]
fn cuentas() {
    let campo = |por: f64| Cuanto::Campo { campo: "n".into(), por };
    let s = json!({"n": 7, "o": "m:x"});
    assert_eq!(campo(0.5).calcular(&s, &sin, false), Some(3));
    assert_eq!(campo(0.5).calcular(&s, &sin, true), Some(4));
    assert_eq!(campo(-0.5).calcular(&s, &sin, false), Some(-3));
    assert_eq!(campo(0.1).calcular(&json!({"n": 30}), &sin, false), Some(3));
    assert_eq!(campo(0.1).calcular(&json!({"n": 30}), &sin, true), Some(3));
    assert_eq!(campo(1e9).calcular(&json!({"n": 1e9}), &sin, false), Some(TOPE));
    assert_eq!(campo(1.0).calcular(&json!({}), &sin, false), None);
    let valor = Cuanto::Valor { valor: "v:v".into(), de: "o".into(), por: 2.0 };
    assert_eq!(valor.calcular(&s, &|v, o| (v == "v:v" && o == "m:x").then_some(8), false), Some(16));
    assert_eq!(valor.calcular(&s, &sin, false), None);
}

#[test]
fn lotes_enteros() {
    let Regla::Conversion(c) = regla(json!({"convierte": "a:p", "en": "b:m", "da": [10, 3]})) else { panic!() };
    assert_eq!(c.lotes(99, 1000, 100), 9);
    assert_eq!(c.lotes(1000, 8, 100), 2);
    assert_eq!(c.lotes(1000, 1000, 5), 5);
    assert_eq!(c.lotes(9, 1000, 5), 0);
    assert_eq!(c.lotes(1000, 2, 5), 0);
    assert_eq!(c.lotes(-50, 1000, 5), 0);
    assert!(c.lotes(i64::MAX, i64::MAX, i64::MAX) * 10 <= TOPE);
}

#[test]
fn quitar_no_descoloca_lo_apagado() {
    let r = |n: i64| json!({"convierte": "objeto:m:a", "en": format!("objeto:m:b{n}"), "da": [1, 1]});
    let antes = json!({"reglas": [r(1), r(2), r(3), r(4)], "apagar": ["puente-reglas.json#2", "puente-reglas.json#4", "otro:x"]}).to_string();
    let v: Value = serde_json::from_str(&quitar(Some(&antes), 2).unwrap()).unwrap();
    assert_eq!(v["apagar"], json!(["puente-reglas.json#3", "otro:x"]));
    let v: Value = serde_json::from_str(&quitar(Some(&antes), 1).unwrap()).unwrap();
    assert_eq!(v["apagar"], json!(["puente-reglas.json#1", "puente-reglas.json#3", "otro:x"]));
    assert!(quitar(Some(&antes), 5).is_err());
}

#[test]
fn una_nueva_no_anula_a_las_demas() {
    let r = |t: &str| leer_regla(&escribir_convierte(t).unwrap()).unwrap();
    let hay = [r("objeto:m:a objeto:m:b 4 1")];
    assert!(cabe_con(&hay, &r("objeto:m:b objeto:m:a 1 4")).is_ok());
    assert!(cabe_con(&hay, &r("objeto:m:b objeto:m:a 1 5")).unwrap_err().starts_with(VUELTA));
    assert!(cabe_con(&hay, &r("objeto:m:a objeto:m:b 2 1")).is_err());
    assert!(cabe_con(&hay, &r("objeto:m:a objeto:m:c 2 1")).is_ok());
}

#[test]
fn vueltas_que_ganan() {
    let c = |de: &str, a: &str, x: i64, y: i64| regla(json!({"convierte": de, "en": a, "da": [x, y]}));
    let mut v = Vueltas::default();
    v.admitir(&c("a:a", "b:b", 10, 1)).unwrap();
    // Volver igual o perdiendo se admite; ganando, no.
    v.admitir(&c("b:b", "a:a", 1, 10)).unwrap();
    assert!(v.admitir(&c("b:b", "a:a", 1, 11)).is_err());
    v.admitir(&c("b:b", "c:c", 1, 3)).unwrap();
    assert!(v.admitir(&c("c:c", "a:a", 3, 11)).is_err());
    v.admitir(&c("c:c", "a:a", 3, 10)).unwrap();
    // Una regla de pagar y sumar también es un cambio.
    let paga = |n: i64| regla(json!({"cada_segundos": 1, "paga": {"b:b": 1}, "suma": {"a:a": n}}));
    assert!(v.admitir(&paga(11)).is_err());
    v.admitir(&paga(10)).unwrap();
    // Lo rechazado no se queda a medias.
    let doble = regla(json!({"cada_segundos": 1, "paga": {"b:b": 1}, "suma": {"a:a": 11, "0:z": 1}}));
    let antes = v.0.len();
    assert!(v.admitir(&doble).is_err());
    assert_eq!(v.0.len(), antes);
}

#[test]
fn valores_por_recetas() {
    let r = |entradas: &[(&[&str], i64)], salida: &str, cantidad: i64| Receta {
        entradas: entradas.iter().map(|(o, n)| (o.iter().map(|x| x.to_string()).collect(), *n)).collect(),
        salida: salida.into(),
        cantidad,
    };
    let tabla: BTreeMap<String, i64> = [("m:lingote", 90), ("m:leche_bucket", 95), ("minecraft:bucket", 90), ("m:tronco", 40)].map(|(k, v)| (k.to_owned(), v)).into();
    let v = completar_valores(&tabla, &[
        r(&[(&["m:pepita"], 9)], "m:lingote", 1),
        r(&[(&["m:lingote"], 1)], "m:pepita", 9),
        r(&[(&["m:lingote"], 9)], "m:bloque", 1),
        r(&[(&["m:tabla", "m:otra_tabla"], 2)], "m:palo", 4),
        r(&[(&["m:tronco"], 1)], "m:tabla", 4),
        r(&[(&["m:leche_bucket"], 3)], "m:tarta", 1),
        r(&[(&["m:nadie"], 1)], "m:cosa", 1),
        r(&[(&["m:palo"], 1)], "m:astilla", 10),
        r(&[(&["m:lingote"], 1)], "m:caro", 1),
        r(&[(&["m:tabla"], 1)], "m:caro", 1),
    ], &BTreeSet::new());
    let de = |k: &str| v.get(k).copied();
    assert_eq!(de("m:lingote"), Some(90)); // lo del mod no se toca
    assert_eq!(de("m:pepita"), Some(10));
    assert_eq!(de("m:bloque"), Some(810));
    assert_eq!(de("m:palo"), Some(5));
    assert_eq!(de("m:tarta"), Some(15)); // devuelve los cubos
    assert_eq!(de("m:cosa"), None);
    assert_eq!(de("m:astilla"), None); // menos de 1 no se regala
    assert_eq!(de("m:caro"), Some(10)); // el camino barato
}

#[test]
fn escribir_desde_el_chat() {
    let una = escribir_une("magia:hechizo clima:temperatura 2").unwrap();
    let otra = escribir_convierte("maquinas:presion magia:mana 10 1").unwrap();
    for mal in ["", "a b 1", "a:b c:d x", "a:b c:d 0", "a:b c:d 1 2"] {
        assert!(escribir_une(mal).is_err(), "{mal}");
    }
    assert!(escribir_convierte("a:b c:d 1").is_err());
    let t = anadir(None, una.clone()).unwrap();
    assert!(anadir(Some(&t), una.clone()).is_err());
    let t = anadir(Some(&t), otra).unwrap();
    assert_eq!(leer_archivo(&t).unwrap().0.len(), 2);
    let t = quitar(Some(&t), 1).unwrap();
    assert!(matches!(leer_archivo(&t).unwrap().0[..], [Ok(Regla::Conversion(_))]));
    assert!(quitar(Some(&t), 2).is_err() && quitar(Some(&t), 0).is_err());
    // Un archivo roto no se pisa; uno con una sola regla se amplía sin perderla.
    assert!(anadir(Some("{roto"), una.clone()).is_err());
    let t = anadir(Some(r#"{"cada_segundos":1,"suma":{"a:b":1}}"#), una).unwrap();
    assert_eq!(leer_archivo(&t).unwrap().0.len(), 2);
}

#[test]
fn explicar() {
    let t = regla(json!({"al_ocurrir": "m:s", "si": {"e": "f"}, "entre": {"c:t": [5, null]}, "paga": {"m:m": 3}, "suma": {"c:t": 2}})).explicar(false);
    assert_eq!(t, "Al ocurrir m:s, si «e» es f y c:t es 5 o más: gasta 3 de m:m, c:t +2");
}

#[test]
fn un_limite_que_no_es_numero_no_se_calla() {
    for si in [json!({"n": {"min": 5, "max": "10"}}), json!({"n": {"min": null, "max": 3}})] {
        assert!(leer_regla(&json!({"al_ocurrir": "a:b", "si": si, "suma": {"a:c": 1}})).is_err());
    }
}

#[test]
fn lo_que_se_ve_en_la_pantalla() {
    let c = regla(json!({"convierte": "fluido:minecraft:lava", "en": "magia:mana", "da": [100, 3]}));
    assert_eq!(c.cosas(), [vec![("fluido", "minecraft:lava", 100)], vec![]]);
    let titulo = |_: &str, n: &str| if n == "magia:mana" { "Maná".to_owned() } else { n.to_owned() };
    assert_eq!(c.explicar_con(false, &titulo), "El conversor cambia 100 de fluido:minecraft:lava por 3 de Maná");
    assert_eq!(c.explicar_con(true, &titulo), "The converter turns 100 of fluido:minecraft:lava into 3 of Maná");
    let e = regla(json!({"cada_segundos": 1, "entre": {"magia:mana": [5, null]}, "efectos": {"minecraft:speed": {"segundos": 3}}}));
    let clase = |c: &str, n: &str| if c.is_empty() { titulo(c, n) } else { format!("{c}/{n}") };
    assert_eq!(e.explicar_con(false, &clase), "Cada segundo, si Maná es 5 o más: da efecto/minecraft:speed 3 s");
    assert_eq!(e.explicar_con(true, &clase), "Every second, if Maná is 5 or more: gives efecto/minecraft:speed 3 s");
    let r = regla(json!({"al_ocurrir": "puente:consumir", "si": {"objeto": ["minecraft:apple", "minecraft:*"]},
        "paga": {"objeto:minecraft:dirt": 2}, "suma": {"magia:mana": 1, "objeto:minecraft:stick": 4}}));
    assert_eq!(r.cosas(), [vec![("item", "minecraft:apple", 1), ("item", "minecraft:dirt", 2)], vec![("item", "minecraft:stick", 4)]]);
}

#[test]
fn menas_y_brutos_valen_lo_que_dan() {
    let r = |entradas: &[(&[&str], i64)], salida: &str, cantidad: i64| Receta {
        entradas: entradas.iter().map(|(o, n)| (o.iter().map(|x| x.to_string()).collect(), *n)).collect(),
        salida: salida.into(),
        cantidad,
    };
    let tabla: BTreeMap<String, i64> = [("m:lingote", 50), ("m:rara", 7)].map(|(k, v)| (k.to_owned(), v)).into();
    let crudos: BTreeSet<String> = ["m:mena", "m:bruto", "m:rara", "m:sola"].map(str::to_owned).into();
    let recetas = [
        r(&[(&["m:mena", "m:bruto", "m:pico"], 1)], "m:lingote", 1),
        r(&[(&["m:mena"], 1)], "m:pepita", 1),
        r(&[(&["m:rara"], 1)], "m:lingote", 1),
        r(&[(&["m:sola"], 1)], "m:nada", 1),
        r(&[(&["m:lingote"], 1)], "m:pepita", 10),
        r(&[(&["m:bruto"], 9)], "m:bloque_bruto", 1),
        r(&[(&["m:bloque_bruto"], 1)], "m:bruto", 9),
    ];
    let v = completar_valores(&tabla, &recetas, &crudos);
    let de = |k: &str| v.get(k).copied();
    assert_eq!(de("m:mena"), Some(50)); // lo que más vale, no la pepita
    assert_eq!(de("m:bruto"), Some(50));
    assert_eq!(de("m:bloque_bruto"), Some(450));
    assert_eq!(de("m:pepita"), Some(5)); // no se encarece ni abarata
    assert_eq!(de("m:rara"), Some(7)); // lo que puso el mod, se respeta
    assert_eq!(de("m:pico"), None); // no es crudo: no se adivina
    assert_eq!(de("m:sola"), None);
}

#[test]
fn adaptadores() {
    let c = leer_adaptador(r#"{"nombre": "Calor", "bloques": ["m:horno"], "dato": "estado.calor", "max": 200}"#).unwrap();
    let a = c.adaptador.unwrap();
    assert_eq!((c.donde, a.dato.len()), (Donde::Lugar, 2));
    assert_eq!((a.cabe(150, 100), a.cabe(150, -200), a.cabe(200, 1)), (50, -150, 0));
    assert_eq!((a.cabe(300, 5), a.cabe(300, -5), a.cabe(-100, -5)), (0, -5, 0));
    for malo in [
        "{",
        r#"{"nombre": "X", "dato": "a"}"#,
        r#"{"nombre": "X", "bloques": ["horno"], "dato": "a"}"#,
        r#"{"nombre": "X", "bloques": ["m:horno"], "dato": "a..b"}"#,
        r#"{"nombre": "X", "bloques": ["m:horno"], "dato": "a", "max": -1}"#,
        r#"{"nombre": "X", "bloques": ["m:horno"], "dato": "a\" set value 1"}"#,
    ] {
        assert!(leer_adaptador(malo).is_err(), "{malo}");
    }
}

#[test]
fn vigilar_adaptadores() {
    assert!(hizo_caso(500.0, 700.0, 700.0, 700.0));
    assert!(!hizo_caso(500.0, 700.0, 500.0, 500.0)); // el mod volvió a poner lo suyo
    assert!(!hizo_caso(500.0, 700.0, 499.0, 498.0)); // y mientras se gasta
    assert!(hizo_caso(500.0, 501.0, 500.0, 499.0)); // un cambio pequeño en algo que baja solo
    assert!(!hizo_caso(500.0, 501.0, 499.0, 498.0));
    assert!(hizo_caso(500.0, 500.0, 480.0, 480.0)); // entró y salió lo mismo: no dice nada
}

#[test]
fn numeros_de_datos() {
    let mas = |t: &str, n| Numero::leer(t).and_then(|x| x.mas(n)).map(|x| x.to_string());
    for (t, n, sale) in [("5b", 2, "7b"), ("300s", -1, "299s"), ("12", 8, "20"), ("7L", 1, "8L"), ("1.5f", 2, "3.5f"), ("0.0d", 3, "3.0d"), ("-4", 1, "-3")] {
        assert_eq!(mas(t, n).as_deref(), Some(sale), "{t}");
    }
    assert_eq!((mas("120b", 10), mas("2147483647", 1)), (None, None)); // no cabe: no se toca
    for malo in ["", "\"5\"", "{a: 1}", "[I; 0, 5]", "inf", "nand", "b"] {
        assert_eq!(Numero::leer(malo), None, "{malo}");
    }
}

#[test]
fn numeros_que_guarda_un_bloque() {
    let v = numeros_de(r#"{Water: 500, "a:b": {Fuel: 1b, "c.d": 4, hondo: {t: 1.5f}}, Items: [{count: 9, Slot: 0b}], arr: [I; 1, 2], n: "7", t: "a, b: {3}", q: 'x"', x: 4, y: 5, z: 6, id: "m:horno", fin: -2L}"#);
    let v: Vec<(String, String)> = v.into_iter().map(|(k, n)| (k, n.to_string())).collect();
    let v: Vec<(&str, &str)> = v.iter().map(|(k, n)| (k.as_str(), n.as_str())).collect();
    assert_eq!(v, [("Water", "500"), ("a:b.Fuel", "1b"), ("a:b.hondo.t", "1.5f"), ("fin", "-2L")]);
    // Lo cortado o raro no cuelga ni rompe.
    for malo in ["", "{", "{a", "{a:", "{a: [", "{a: \"", "{a: {b: 1", "hola", "{\"\\"] {
        numeros_de(malo);
    }
}

#[test]
fn adaptadores_del_jugador() {
    assert_eq!(leer_adapta("Water Agua 1000"), Ok(("Water".into(), "mio:agua".into(), Some(1000))));
    assert_eq!(leer_adapta("a.b mio:fuego_2"), Ok(("a.b".into(), "mio:fuego_2".into(), None)));
    for malo in ["", "Water", "Water agua cero", "Water agua 0", "Water água", "a b c d"] {
        assert!(leer_adapta(malo).is_err(), "{malo}");
    }
    let olla = Origen::Bloques(vec!["m:olla".to_owned()]);
    let uno = con_adaptador(None, "mio:agua_fria", None, &olla, "Water", Some(9)).unwrap();
    let c = leer_adaptador(&adaptadores_del_usuario(Some(&uno)).unwrap()["mio:agua_fria"].to_string()).unwrap();
    assert_eq!(c.titulo, "Agua fria");
    assert!(con_adaptador(Some(&uno), "mio:agua_fria", None, &olla, "x", None).is_err());
    assert!(con_adaptador(Some("no"), "mio:a", None, &olla, "x", None).is_err()); // un archivo roto no se pisa
    let dos = con_adaptador(Some(&uno), "mio:otra", None, &olla, "Water", None).unwrap();
    let a = |t: &str, n: &str| leer_adaptador(&adaptadores_del_usuario(Some(t)).unwrap()[n].to_string()).unwrap().adaptador.unwrap();
    assert!(a(&dos, "mio:otra").choca(&a(&dos, "mio:agua_fria")));
    assert!(sin_adaptador(Some(&uno), "mio:x").is_err());
    assert_eq!(sin_adaptador(Some(&uno), "mio:agua_fria").unwrap(), "{}");
}

#[test]
fn adaptadores_de_lo_que_lleva_el_jugador() {
    let uno = con_adaptador(None, "mio:mana", Some("Maná"), &Origen::Jugador, "Magia.mana", Some(200)).unwrap();
    let dos = con_adaptador(Some(&uno), "mio:sed", Some("Sed"), &Origen::Marcador, "a.sed", None).unwrap();
    let todos = adaptadores_del_usuario(Some(&dos)).unwrap();
    let c = |n: &str| leer_adaptador(&todos[n].to_string()).unwrap();
    let (mana, sed) = (c("mio:mana"), c("mio:sed"));
    assert_eq!((mana.titulo.as_str(), mana.donde, sed.donde), ("Maná", Donde::Jugador, Donde::Jugador));
    let (mana, sed) = (mana.adaptador.unwrap(), sed.adaptador.unwrap());
    assert_eq!((mana.dato.len(), sed.dato.len(), sed.camino().as_str()), (2, 1, "a.sed"));
    assert!(mana.choca(&mana) && !mana.choca(&sed) && !sed.choca(&Adaptador { de: Origen::Jugador, ..sed.clone() }));
    assert!(leer_adaptador(r#"{"nombre": "X", "de": "vaca", "dato": "a"}"#).is_err());

    let libre = |t| nombre_libre(Some(&dos), t).unwrap();
    assert_eq!(libre("Maná"), ("mio:mana_2".to_owned(), "Maná 2".to_owned()));
    assert_eq!(libre("Presión alta!").0, "mio:presion_alta");
    assert_eq!(libre("魔力").0, "mio:dato");
    assert!(nombre_libre(Some("no"), "x").is_err());
}

#[test]
fn nombres_y_topes_que_se_adivinan() {
    for (dato, sale) in [("manaPoints", "Mana points"), ("mod:cosas.HeatLevel2", "Heat level2"), ("XP", "Xp"), ("a_b-c", "A b c"), ("mod:", "Mod"), ("ts.mana", "Mana")] {
        assert_eq!(titulo_del_dato(dato), sale);
    }
    let n = numeros_de("{Mana: 5, MaxMana: 80, MaxHeat: 9, Heat: 3, Otro: 1, g: {agua: 4, capacidad: 16}, h: {a: 9, max: 5}}");
    let max = |d: &str| maximo_del_dato(d, &n);
    assert_eq!((max("Mana"), max("Heat"), max("g.agua")), (Some(80), Some(9), Some(16)));
    // Con dos topes y ninguno suyo, o uno menor que lo que ya hay, no se adivina.
    assert_eq!((max("Otro"), max("h.a"), max("MaxMana"), max("nada")), (None, None, None, None));
}

#[test]
fn reglas_desde_la_pantalla_del_jugador() {
    let dicha = |e: Value| leer_regla(&escribir_jugador(&e).unwrap()).unwrap().explicar(false);
    let sed = json!({"cuando": "tiempo", "cada": 5, "gasta": ["m:mana", 5], "da": ["c:sed", 1], "si": ["c:sed", true, 10]});
    assert_eq!(dicha(sed), "Cada 5 segundos, si c:sed es 10 o menos: gasta 5 de m:mana, c:sed +1");
    let agachado = json!({"cuando": "agachado", "cada": 1, "gasta": ["puente:niveles", 1], "da": ["efecto:minecraft:speed", 10], "si": null});
    assert_eq!(dicha(agachado.clone()), "Cada segundo, si estás agachado: gasta 1 de puente:niveles, da minecraft:speed 10 s");
    assert_eq!(dicha(json!({"cuando": "m:hechizo", "cada": 1, "da": ["c:calor", 2]})), "Al ocurrir m:hechizo: c:calor +2");
    let regla = leer_regla(&escribir_jugador(&agachado).unwrap()).unwrap();
    let Regla::Reaccion(r) = &regla else { panic!() };
    assert!(r.si[0].cumple(&json!({"agachado": "si"})) && !r.si[0].cumple(&json!({"agachado": "no"})));
    for malo in [
        json!({}),
        json!({"cuando": "tiempo", "cada": 5}),
        json!({"cuando": "tiempo", "cada": 0, "da": ["a:b", 1]}),
        json!({"cuando": "tiempo", "cada": 5, "gasta": ["a:b", 1], "da": ["a:b", 5]}),
        json!({"cuando": "tiempo", "cada": 5, "da": ["a:b", -1]}),
        json!({"cuando": "tiempo", "cada": 5, "gasta": ["a:b", -1]}),
        json!({"cuando": "raro", "cada": 5, "da": ["a:b", 1]}),
        json!({"cuando": "tiempo", "cada": 5, "da": ["a:b", 1], "si": ["a:b", true, null]}),
    ] {
        assert!(escribir_jugador(&malo).is_err(), "{malo}");
    }
}

#[test]
fn encender_y_apagar_reglas() {
    let apagadas = |t: &str| leer_archivo(t).unwrap().1;
    let uno = encender(None, "m:clima#2", false, &[]).unwrap();
    assert_eq!(apagadas(&uno), ["m:clima#2"]);
    assert_eq!(apagadas(&encender(Some(&uno), "m:clima#2", false, &[]).unwrap()).len(), 1);
    assert!(apagadas(&encender(Some(&uno), "m:clima#2", true, &[]).unwrap()).is_empty());
    // Apagada por su archivo entero.
    assert_eq!(apagadas(&encender(Some(r#"{"apagar": ["m:clima"]}"#), "m:clima#2", true, &["m:clima#1".into(), "m:clima#2".into()]).unwrap()), ["m:clima#1"]);
    // Las reglas que ya había se quedan, también en un archivo que es solo una lista.
    let lista = r#"[{"al_ocurrir": "a:b", "suma": {"c:d": 1}}]"#;
    let t = encender(Some(lista), "puente-reglas.json#1", false, &[]).unwrap();
    assert_eq!((leer_archivo(&t).unwrap().0.len(), apagadas(&t).len()), (1, 1));
    assert!(encender(Some("{mal"), "a:b", false, &[]).is_err());
}
