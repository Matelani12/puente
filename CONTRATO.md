# Contrato del puente, versión 1

Lo único que un mod necesita para conectarse. No enlaza código de nadie.

## La puerta

Cada mod declara el registro `<su id>:puerta_v1` con una sola entrada,
`<su id>:puerta`, del tipo:

    Arc<dyn Fn(&mut dyn ServerHost, &str, &str) -> Result<String, String> + Send + Sync>

Recibe una operación y un JSON, y devuelve un JSON o un texto de error. Todo lo
demás va dentro del JSON, así que este tipo no cambia nunca. Funciona en el lado
del servidor (también en un mundo de un jugador).

## Lo que responde la puerta de un mod

| Operación | Entrada | Respuesta |
|---|---|---|
| `anuncio` | `{}` | `{contrato:[1,0], mod, version, datos:[{tipo,version}], servicios:[{nombre,firma,version}], escucha:[tipo]}` |
| `datos` | `{tipo}` | `[{id, valor}]` |
| `servicio` | `{nombre, args}` | lo que diga su firma |
| `aviso` | `{tipo, origen, valor}` | se ignora |

Solo `anuncio` es obligatoria. Nombres siempre con el id delante: `mimod:temperatura`.
Versiones `[mayor, menor]`: se entienden si la mayor es igual y la menor ofrecida
no es más baja que la pedida.

## Lo que responde la puerta del puente (`puente:puerta_v1`)

| Operación | Entrada | Respuesta |
|---|---|---|
| `mods` | `{}` | anuncios aceptados y rechazados, con el motivo |
| `datos` | `{tipo, version}` | `{generacion, entradas:[{origen, id, valor}]}`, en orden fijo |
| `servicio` | `{nombre, firma, version, args}` | la respuesta del mod que lo ofrece |
| `avisar` | `{tipo, origen, valor}` | a cuántos llegó y quién falló |
| `cambio` | `{tipo}` | sube la generación de ese tipo y olvida su copia |

Cuando todos los mods están leídos, el puente envía el aviso `puente:listo`.
Antes de ese aviso no se piden datos.

## Reglas del núcleo

1. No menciona ningún mod ni ninguna mecánica: ni metales, ni aspectos, ni temperatura.
2. Un error, una respuesta que no es JSON o un `panic` ajeno se anota con el nombre
   del mod y no detiene a los demás.
3. No llama a otro mod mientras retiene un cerrojo.
4. Más de 8 llamadas anidadas se cortan con un error. También se cortan las que
   pasen de 1000 llamadas a otros mods dentro de una misma petición inicial, anidadas
   o no; la cuenta vuelve a cero cuando esa petición termina (desde la 0.2.1).
5. El resultado no depende del orden de carga.
6. Las excepciones del usuario pueden apagar un mod, un tipo o una entrada.

## Módulos incluidos, fuera del núcleo

`puente:material` se obtiene de las etiquetas `c:` y de los anuncios. Usa la misma
puerta que cualquier mod. Si dos mods ofrecen el mismo metal, se guardan los dos y
el preferido sale de la lista de preferencia o, en empate, del nombre.

## Aclaraciones de la versión 0.2.0 (añadidas al construir la fase 1)

- Los nombres de operación y sus campos no cambian. `servicio` admite además
  `origen` (opcional), para nombrar a los dos mods cuando no se entienden.
- `avisar` no devuelve el aviso a quien lo envía (`origen`).
- `puente:listo` se entrega a todos; solo se anota el fallo de quien lo escucha.
- Si varios mods ofrecen el mismo servicio y firma, se usa el preferido.
- `puente:material`: `id` es el nombre del metal (`tin`, como en `c:ingots/tin`) y
  `valor` es `{items:[id de objeto]}` (las entradas por etiqueta llevan además `etiqueta`).
  Las entradas del mismo `id` salen juntas, la preferida primero.
- Excepciones: `config/puente/excepciones.json` y `sunrise-mods/puente-excepciones.json`
  (este se ve desde Archivos en el teléfono); se suman. Se releen con `/reload`;
  un mod apagado al entrar al mundo solo vuelve al entrar de nuevo.

      {"mods": ["id"], "tipos": ["id:nombre"], "preferencia": ["id"],
       "entradas": [{"tipo": "puente:material", "id": "tin", "origen": "puente"}]}

- Desde la 0.2.2, `mods` responde también `preferencia`: los ids que el usuario puso en sus
  excepciones. Sirve para elegir entre objetos que solo tienen etiqueta, sin anuncio.

## Metal que nadie conocía (fase 2)

El mod dueño del metal declara también su fluido y lo dice en `puente:material`:

    {"items": ["m:lingote"],
     "formas": {"nugget": "m:pepita", "ingot": "m:lingote", "storage_block": "m:bloque",
                "raw_material": "m:bruto", "ore": "m:mena"},
     "fundido": {"fluido": "m:lunarium_fundido", "temperatura": 700}}

`formas` y `fundido` son opcionales, y sobran las formas que no existan. Las
cantidades no se anuncian: las pone quien funde, para que nadie gane material.
Un metal sin `fundido` y sin fluido conocido no se funde; no es un error.

El fluido debe tener forma en el mundo (`"world"` en `data/<mod>/sunrise/fluid/<nombre>.json`;
puede ir con `"bucket": false`). Sin ella el juego no tiene con qué dibujarlo dentro de un
tanque y sale la textura de «falta» (visto en el juego). Objetos y fluido deben ser del mod
que los anuncia.

## Recetas que solo existen en el código (desde la 0.3.0)

Las recetas que son archivos (`data/<mod>/recipe/*.json`) **no hay que declararlas**:
«JEI para Starling» ya las lee solo, también las de tipos nuevos. Esto es solo para
las recetas que tu mod hace en código y no están en ningún archivo.

Declara el registro `<su id>:recetas_v1`, de tipo `String`, y mete una entrada por receta
(en `Hooks::register`). No hace falta depender del puente ni de JEI: sin ellos no pasa nada.

    const RECETAS: RegistryKey<String> = RegistryKey::new("mimod:recetas_v1");
    r.declare_registry(RECETAS, RegistryOptions::new());
    r.register_entry(RECETAS, "mimod:mi_receta", texto_json.to_owned());

El texto es siempre así:

    {"estacion": "mimod:altar",
     "titulo": "Altar",
     "entradas": [{"item": "minecraft:glowstone_dust", "cantidad": 2},
                  {"etiqueta": "c:ingots/iron"},
                  {"fluido": "minecraft:lava", "mb": 250}],
     "salidas":  [{"item": "mimod:esencia", "cantidad": 3, "probabilidad": 0.25}]}

- `estacion`: el objeto o bloque donde se hace (sale como icono). `titulo`: hasta 64 letras;
  también puede ser una clave de idioma.
- Cada parte lleva **uno** de `item`, `etiqueta` o `fluido`, con el mod delante.
- `cantidad` de 1 a 99 (1 si falta); `mb` de 1 a 1000000 (1000 si falta); `probabilidad`
  de más de 0 a 1.
- De 1 a 16 entradas y de 1 a 16 salidas; 4096 bytes por receta; 500 recetas por mod.

El puente publica un único complemento, `puente:jei_plugin_v1`, con una categoría por
cada par de estación y título. Reglas:

- Una receta mal escrita, o con algo que el juego no conoce, se salta y se anota en el
  registro del juego con el motivo (`puente: receta ignorada …`). Las demás siguen.
- Si ya hay una receta de archivo con **las mismas cosas** de entrada y de salida, la
  declarada no se repite (`no se repite`). No se miran las cantidades: dos recetas que
  solo se distinguen en eso cuentan como la misma.
- Las excepciones del usuario sirven: `mods`, `tipos: ["puente:recetas"]` (apaga todas)
  y `entradas: [{"tipo": "puente:recetas", "id": "mimod:mi_receta", "origen": "mimod"}]`.
- La lista se fija al arrancar: no cambia con `/reload`.

La forma de `puente:jei_plugin_v1` es la que pide «JEI para Starling» 26.3.4 (su `jei_plugin_v1`).
Si JEI la cambia y le cambia el nombre, o los tipos dejan de coincidir, JEI simplemente
no verá el complemento; no puede romper el juego.

## Conexión automática (desde la 0.4.0)

Sirve también a mods que no conocen el puente. Al abrir el mundo y en cada `/reload`, el
puente lee los objetos y bloques registrados, las etiquetas y las recetas de todos, y
**suma** las etiquetas comunes que faltan. Nunca quita ni cambia una etiqueta y nunca toca
un objeto de `minecraft`. Desde la 0.5.0 además calcula algunas recetas de máquinas (abajo).

Desde la 0.7.0 el puente también conoce las etiquetas `c:` que Starling lleva en su código, sin archivo
(`c:ingots/copper`…): `puente/src/auto/comunes.json`, que rehace `herramientas/comunes.py` si cambia la versión del juego.

### Qué hace falta para etiquetar

El nombre solo **propone** y otra señal tiene que **confirmar**.

| Nombre | Etiqueta |
|---|---|
| `x_ingot`, `x_nugget`, `x_dust`, `x_plate`, `x_rod`, `x_gem` (o al revés: `ingot_x`) | `c:ingots/x`, `c:nuggets/x`, `c:dusts/x`, `c:plates/x`, `c:rods/x`, `c:gems/x` |
| `x_block`, `block_of_x`, `raw_x_block` | `c:storage_blocks/x`, `c:storage_blocks/raw_x` (objeto y bloque) |
| `raw_x` · `x_ore`, `deepslate_x_ore`, `nether_x_ore` | `c:raw_materials/x` · `c:ores/x` |
| `x_planks` | `minecraft:planks` |
| `x_log`, `x_wood`, `stripped_x_log` | `<mod>:x_logs`, que se suma a `minecraft:logs_that_burn` |

Cada etiqueta `c:` hija se suma también a su madre (`c:ingots`…). Todas las entradas de
objetos son opcionales (`required: false`).

Señales que confirman: un par de recetas 9 a 1 y 1 a 9; fundir mena, bruto o polvo y que
salga el lingote o la gema; 1 tronco que da de 2 a 4 tablones; una etiqueta antigua
`forge:` o ya común; o una receta que lo saca de otro miembro ya confirmado. Solo cuentan
las recetas de mesa y de horno sin azar ni condiciones.

No se etiqueta si daría material de más: un bloque o una pepita que no van de 9 en 9, una
mena o un bruto que se fabrican con su propio metal, polvo o placa que salen a más de uno
por lingote, varas a más de dos, o tablones a más de cuatro por tronco.

Límites conocidos:
- Si dos mods suman archivos de etiqueta calculados con el mismo nombre, el juego se queda
  con uno (los archivos normales de cada mod sí se juntan).
- Las etiquetas de datapacks del mundo que no sean de objetos se ven una recarga tarde.
- Una receta que pide una etiqueta que **ningún archivo declara** impide que el juego
  arranque (Starling 0.9.3), con o sin puente. Quien la pida debe declararla vacía
  (`{"values": []}`), como hacen los mods de prueba.
- Las órdenes `/clear #c:ingots` y `/execute if block … #c:ores` no ven en la etiqueta madre
  lo sumado al cargar; las recetas y las etiquetas que leen los mods sí (visto en el juego).

### Polvos (desde la 0.5.0)

Señal más débil, marcada «nombre + material conocido»: `x_dust` / `dust_x` se etiqueta si
`c:ingots/x` o `c:gems/x` ya tiene algo del mismo mod o de `minecraft`. No se etiqueta si
alguna receta legible (de cualquier tipo) da más de 1 polvo por lingote o gema, más de 9 por
bloque, más de 2 por mena o bruto, o si solo se hace de cosas que no son del material.
Nombres compuestos (`dirty_dust_x`) no cuentan. Se apaga con `"tipos": ["puente:polvos"]`.
Límite: las recetas escritas en código no se ven.

### Etiquetas madre (desde la 0.5.0)

Si existe `c:<carpeta>/<x>` (ingots, nuggets, gems, dusts, plates, rods, raw_materials,
storage_blocks, ores; objetos y bloques) y sus cosas no están en `c:<carpeta>`, se suma.
No se crean etiquetas hijas nuevas.

### Recetas calculadas (desde la 0.5.0)

Para un tipo de máquina de un mod (y horno/alto horno solo para seguir lo calculado):
si la misma receta existe para **3 materiales o más** cambiando solo el material, se hace
para otro material cuando:
- hay algo en la etiqueta de entrada y ninguna receta de ese tipo lo acepta ya (una receta
  con condiciones ocupa el sitio pero no cuenta como ejemplo);
- cada salida que depende del material es un objeto ya registrado por el mismo mod, o el
  representante de la etiqueta `c:` (preferencia del usuario, `minecraft`, orden de id);
- todos los ejemplos coinciden en cantidades, azar y demás campos (la experiencia: la menor).
  Un extra (desperdicios, experiencia) se copia si lo dan todos; si solo cambia cuánto, el que menos (0.8.3);
- ninguna receta de mesa u horno deja sacar de más, ni lo que saldría ya cuesta más material.

Nunca inventa objetos. Ids `puente:calculada/<tipo>/<entrada>` (varias entradas, unidas con `__`).
Se apaga con `"tipos": ["puente:recetas_calculadas"]` (y con `puente:etiquetas`, todo).
Ojo: si un mod apagó esa receta a propósito dejando un archivo sin `type`, el puente la
calcula igual.

**Con varios ingredientes (desde la 0.7.0)**, solo en máquinas de mods:

- *Un material y algo fijo, o varias piezas del mismo material* (lingote + molde → placa): igual que arriba, con 3
  materiales de ejemplo o más. Debe entrar al menos una etiqueta `c:`, y no puede haber ya una receta de esa máquina
  que acepte todo lo mismo junto. Lo fijo (molde, líquido, energía) se copia tal cual.
- *Aleaciones* (cobre + estaño → bronce): si dos tipos de máquina ya hacen **3 aleaciones o más** iguales, con las mismas
  cantidades, y ninguna con lo mismo saca otra cosa, a cada una se le pasan las que solo tiene la otra. Se escriben como
  lo hace la máquina que recibe (contando o repitiendo), sin usar más huecos de los que ya usa.
- Se salta lo que no se entiende: envoltorios desconocidos, salidas por campos raros, azar en aleaciones, «probabilidad»
  de más de 1, un material dentro de un líquido (`molten_tin`) o máquinas donde el tiempo o la energía cambian de una
  aleación a otra.

Desde la 0.7.1 también las recibe la pantalla de cada jugador, así que JEI las enseña como las demás.

### Verlo y apagarlo

`/puente` da el resumen, `/puente auto` la lista y `/puente porque <texto>` el motivo de
cada objeto o receta (sin texto, explica cómo usarlo). El archivo lista también las madres,
las recetas calculadas y las que no se calcularon, con el porqué. La lista entera queda en `sunrise-mods/puente-conexiones.txt`.

En las excepciones (releídas con `/reload`):

    {"tipos": ["puente:etiquetas"],     // apaga la conexión automática entera
     "mods": ["id"],                    // no tocar objetos de ese mod
     "etiquetas": ["c:ores/tin"],       // no sumar nada a esa etiqueta
     "objetos": ["mimod:placa"]}        // no tocar ese objeto

(Sin los comentarios: el archivo es JSON.)

### Datos para mods que sí conocen el puente

Por la puerta, con `datos` y versión `[1,0]`; se suman al contrato sin cambiarlo.

| Tipo | `id` | `valor` |
|---|---|---|
| `puente:familia` | material | `{formas: {ingot: [ids], …}, senales: {id: motivo}}` |
| `puente:receta` | id de la receta | `{tipo, entradas: [{item|etiqueta|fluido, cantidad|mb}], salidas, senal}` |
| `puente:maquina` | tipo de receta | `{estacion, recetas, senal}` |

`puente:familia` incluye lo que ya venía etiquetado y tiene una señal. En `puente:receta`
entran las de cualquier tipo en las que se reconocen entradas y salidas; con varias opciones
en un hueco se dice la primera. Una máquina solo sale si se sabe su estación (tipo del juego,
o un objeto con el mismo nombre que el tipo).

## Formas comunes (0.6.0)

Para que mecánicas distintas (maná, temperatura, presión…) se entiendan, cada mod dice qué tiene con unas
pocas formas. El puente no sabe qué significan. Qué pasa entre ellas lo dicen las **reglas**.

Son tipos de datos normales, versión `[1, 0]`; el nombre completo es `<mod>:<id>`:

| Tipo | Para qué | `valor` |
|---|---|---|
| `puente:recurso` | cantidad guardada en un bloque o jugador | `nombre`, `servicio`, `donde` (`"bloque"` por defecto, o `"jugador"`) |
| `puente:valor_jugador` | cantidad de un jugador | `nombre`, `servicio` |
| `puente:estado_lugar` | cantidad de un sitio del mundo | `nombre`, `servicio` |
| `puente:valor_objeto` | cuánto vale cada objeto | `nombre`, `tabla` {objeto: entero}, `calcular` (completa por recetas) |
| `puente:suceso` | algo que pasa | `nombre`, `campos` |

**Servicio de una cantidad.** Firma `puente:cantidad`, versión `[1, 0]`. Recibe `nombre`, `op` (`leer` o `sumar`),
`jugador` o bien `dimension` y `pos` (a veces `lado`), y al sumar `cantidad` (negativa = quitar) y `simular`.

- `leer` → `{"cantidad": n, "max": m}`; `cantidad` `null` = ahí no hay.
- `sumar` → `{"sumado": n}`: lo que cambió de verdad. Nunca más de lo pedido ni en sentido contrario. Con `simular`
  no cambia nada. Un error significa que no cambió nada.

**Avisar de un suceso.** Op `avisar`, tipo `puente:suceso`, `valor` = `{"suceso": "<id>", …campos}` con `jugador`,
o `dimension` y `pos`, para saber dónde ocurre.

**Lo que ya pone el puente.** Cantidades `puente:energia`, `puente:vida` (quitar no mata), `puente:comida`,
`puente:niveles`, `fluido:<id>` y `objeto:<id>` (tanques y cofres de cualquier mod). Sucesos `puente:matar`
(`criatura`), `puente:romper` (`bloque`), `puente:consumir` (`objeto`) y `puente:fabricar` (`objeto`, `cantidad`).
Servicio `puente:valor_de`: cuánto vale un objeto.

### Reglas

En `data/<mod>/puente/reglas/*.json` (de un mod o datapack) o en `sunrise-mods/puente-reglas.json` del jugador
(`{"reglas": […], "apagar": ["mod:regla"]}`), que va primero y gana. Se releen con `/reload`.

    {"al_ocurrir": "magia:hechizo", "si": {"elemento": "fuego"}, "suma": {"clima:temperatura": 5}}
    {"cada_segundos": 5, "entre": {"clima:temperatura": [40, null]}, "paga": {"magia:aura": 1}, "suma": {"clima:sed": 1}}
    {"convierte": "maquinas:presion", "en": "magia:mana", "da": [10, 1]}

- `si` compara campos: texto, lista, `"twilightforest:*"` o `{"min": 1, "max": 5}`. `entre` mira cantidades.
- `paga` es todo o nada, y no cobra si lo que da ya está lleno. También hay `efectos`: {id: {`segundos`, `nivel`}}.
- Una cantidad es un entero, `{"campo": "poder", "por": 0.5}` o `{"valor": "magia:valor", "de": "objeto", "por": 1}`.
- Con `cada_segundos`, `"si": {"agachado": "si"}` (o `"no"`) mira si el jugador está agachado (0.14.0).
- `convierte` lo hace el bloque **conversor**, entre lo que tiene detrás y lo que tiene delante, una vez por segundo
  (`lotes_por_segundo`, 20 si no se dice).
- Si falta un mod, la regla espera. Si está mal escrita, `/puente reglas` dice por qué.
- Se rechazan las conversiones que al dar la vuelta regalan recursos. Una regla no se dispara a sí misma.

**Menas y brutos (0.8.1).** Con `calcular`, las menas (`c:ores`) y los materiales en bruto (`c:raw_materials`), o los
que el puente reconoce, valen lo que sale de ellos en el horno; si salen cosas distintas, la que más vale. Lo que puso el mod
no se toca.

**En JEI (0.8.0).** «Usos» del conversor enseña cada regla en marcha con el nombre que puso su mod; el objeto o
líquido que gasta o da una regla también lleva a ella, y cada `puente:valor_objeto` tiene su página «Valor: …». No hay
que declarar nada: sale de los `nombre` de las formas. Se pone al día al entrar al mundo y con `/reload`. Se apaga con
`{"tipos": ["puente:conexiones"]}` en las excepciones.

**Idiomas (0.9.0).** Cada jugador lee las órdenes, el conversor y las páginas de JEI en español o, si usa otro idioma, en
inglés; la consola, según el sistema. Los nombres que ponen los mods, los ids, los motivos que recibe otro mod por la puerta y
el registro del juego no se traducen. Órdenes en inglés: `why`, `mechanics`, `rules`, `link`, `convert`, `remove`.

Órdenes: `/puente jugador` (pantalla para unir lo del jugador, 0.14.0), `/puente mecanicas`, `/puente reglas`; con permisos, `/puente une <suceso> <cosa> <cantidad>`,
`/puente convierte <de> <a> <gasta> <da>` y `/puente quita <n>`. Se apagan todas con
`{"tipos": ["puente:regla"]}` en las excepciones. Ejemplos completos: `pruebas/formas/`.

## Adaptadores (desde la 0.10.0)

`data/<mod>/puente/adaptadores/<x>.json` crea la cantidad `<mod>:<x>` (de un lugar) a partir de un número que guarda un bloque ajeno:

    {"nombre": "Agua", "bloques": ["mod:bloque"], "dato": "a.b", "max": 1000, "si_falta": 0}

- Desde la 0.16.0, en lugar de `bloques`: `"de": "jugador"` (los datos sueltos de cada jugador, `NeoForgeData`; `dato` es el camino)
  o `"de": "marcador"` (un objetivo de `/scoreboard`; `dato` es su nombre entero). La cantidad es entonces de un jugador.
  Los marcadores que lleva el juego (`health`, `food`, `xp`…) solo se leen.
- `dato` es el camino dentro de los datos del bloque. `si_falta` es opcional: sin él, un bloque sin ese dato no cuenta.
- Dos adaptadores no pueden usar el mismo dato del mismo bloque: el segundo se rechaza. Así una regla no da recursos gratis.
- Los del jugador están en `sunrise-mods/puente-adaptadores.json` y se llaman `mio:<x>`.
- Se lee y se escribe como la orden `/data`, y el mod dueño se entera. Si un bloque repone su número 3 veces seguidas, el
  adaptador se apaga hasta recargar.
- Un mod apagado en las excepciones no se adapta.

## Menú (desde la 0.10.0)

Opciones → Mods → Puente → Config: los mods con los que se une cada uno y un interruptor. Escribe `mods` en
`sunrise-mods/puente-excepciones.json` y recarga al cerrarlo. En el servidor de otro solo se mira.

## Pantalla del conversor (desde la 0.11.0)

- Canales `puente:conversor` (servidor → pantalla) y `puente:conversor_orden` (pantalla → servidor), opcionales. Quien tenga un
  puente más viejo lo lee en el chat, como antes. No son para otros mods: pueden cambiar.
- Lo apagado se guarda en cada conversor (`puente:apagadas`), por lo que dice la regla y no por su número. Al romperlo se olvida.
- Crear y quitar piden el mismo permiso que `/puente convierte` y escriben el mismo archivo. Una regla que no sirve no se queda en él.

## Precios sugeridos (desde la 0.12.0)

- Solo proponen: ninguna regla se crea ni se cambia sin que el jugador la acepte. Están en `puente/src/formas/precio.rs`, en puntos.
- Un objeto vale lo que cuestan sus ingredientes por el camino más barato, también los de otros mods. Sin receta ni valor, no hay precio.
- Desde la 0.13.0 cuentan también las recetas de máquinas de cualquier mod que vengan en archivos: comprar algo cuesta al menos lo
  que una máquina saca de ello, y nada se vende por más de lo que cuesta sacarlo. Se lee `ingredient(s)`/`input(s)` y
  `result(s)`/`output(s)`, con `count`, `amount`, `fluid` y `chance`. Si la receta gasta algo más que no se conoce (maná, esencias,
  pasos), no se usa. Las que un mod hace solo por código no se ven.
- Un mineral que nada explica cuenta como el hierro y sale como aproximado.
- Una cantidad de un mod vale lo que diga una regla que ya la cambie por algo conocido. **Para fijar el precio justo de tu maná,
  trae en tu mod una regla que lo una con un objeto del juego.** Sin eso se calcula por el máximo del bloque y sale como aproximado.
- No se propone lo que ya hace otra regla ni lo que, al volver, daría recursos gratis.

## Cómo es cada material (desde la 0.17.0)

`puente:propiedades`: una entrada por cada `c:ingots/<x>`, para el mod que hace cosas con materiales (herramientas, piezas…):

    {"id": "thaumium", "origen": "puente", "valor": {"nombre": "Thaumium", "items": ["thaumcraft:thaumium_ingot"], "color": "63548F",
     "herramienta": {"durabilidad": 500, "velocidad": 7.0, "dano": 2.5, "nivel": "diamond", "de": ["thaumcraft:thaumium_pickaxe"]}}}

- **Nada se inventa.** `herramienta` sale de las herramientas que se reparan con ese lingote y solo con él, la mejor clase
  primero (pico, espada, hacha, pala, azada). Sin ninguna que pique, el campo no está: ese material no sirve para herramientas.
- `dano` es el del material (el pico suma 1 y la espada 3 aparte, como en el juego). `nivel`: `wooden`, `stone`, `iron`,
  `diamond` o `netherite`; el de un mod con niveles suyos es el mejor del juego que no pica menos cosas.
- `color` (`RRGGBB`) sale del dibujo del lingote. **El servidor no tiene dibujos**, tampoco en un mundo propio, así que lo normal
  es que falte: se pide en el juego del jugador, en el registro `puente:color_v1`, entrada `puente:color`:
  `Arc<dyn Fn(&dyn Host, &str) -> Option<String> + Send + Sync>` (el texto es el id del objeto).
- El dueño del material puede anunciar su propia entrada `puente:propiedades`, con los campos que quiera: manda sobre la del puente.
- Quien lo use: guardar el id del material, no sus números; si un día falta, dejar el objeto como estaba.
- `/puente materiales` (`/puente materials`) enseña la lista. Lo usa Tinkers' 1.1.4.
