# Connect your mod through Puente

For Starling mod makers. Your mod **does not depend on Puente**: without it, everything works as before.
The exact formats are in [CONTRATO.md](../CONTRATO.md) (in Spanish). [Español](GUIA.md)

## What do you need?

| Your mod has… | Do this |
|---|---|
| metals, gems, dusts, woods | step 1, no code |
| a machine with recipes | step 1, no code |
| tanks or pipes | Starling's `FLUIDS` capability; Puente is not needed |
| mana, heat, thirst, pressure… | steps 2 and 3 |

## 1. Materials and recipes (no code)

- **Plain names:** `tin_ingot`, `tin_nugget`, `tin_block`, `raw_tin`, `tin_ore`, `tin_dust`, `tin_plate`.
- **Your own tags** if you can: your ingot in `c:ingots/tin`. What is already tagged is left alone.
- **Recipes in files** (`data/<your_mod>/recipe/*.json`): Puente and JEI read them by themselves.
- **Ask for tags in recipes** (`#c:ingots/tin`), not for one mod's item.
- **Got a machine?** With matching recipes for three metals or more, Puente works out those of new metals.

> If a recipe asks for a tag that no file declares, the game **does not start** (Starling 0.9.3).
> Declare it, even empty: `data/c/tags/item/ingots/tin.json` with `{"values": []}`.

**Your metal inside other mods' tools (0.17.0).** If your mod has a pickaxe (or axe, shovel, hoe) repaired with your ingot
(`minecraft:repairable`), Puente works out its durability, speed, damage, level and colour, and a mod that builds things
out of materials can use it. Tinkers' 1.1.4 does: tool heads, handles and bindings of your metal, tinted with its colour.
Check it with `/puente materials`. Without a tool of its own a metal is not offered: Puente does not make numbers up.

**Does your mod build things out of materials?** Ask Puente's door for `puente:propiedades` and you get every other mod's
metals. The fields and the colour call are in `CONTRATO.md`, last section.

## 2. A mechanic of your own (one function)

[`plantilla/`](plantilla/) is a small, complete mod (its comments are in Spanish). For a new mod, copy it and change
`mi_mod` to your id. For a mod you already have:

1. In `sunrise-mod.toml`, add `"registries"` to `capabilities`. In `Cargo.toml`, `serde_json = "1"`.
2. From `plantilla/src/lib.rs`, copy the type `Puerta`, the two constants and the functions `puente` and `puerta`.
3. Copy into your `register` the two lines that register the door.
4. Replace `calma` with your mechanic. It only has to **read** (`leer`) and **add** (`sumar`), and report what really changed.
5. When something happens in your mod, tell the others as `avisar_de_un_susto` does.

What the door answers, all of it JSON:

| Operation | Answer |
|---|---|
| `anuncio` (required) | who you are and what you offer: `datos` (data), `servicios` (functions), `escucha` (notices) |
| `datos` | your list for the `tipo` asked: `[{"id": "calma", "valor": {…}}]` |
| `servicio`, `op: "leer"` | `{"cantidad": 40, "max": 100}`; `null` as the amount means there is none here |
| `servicio`, `op: "sumar"` | `{"sumado": 5}`, what really changed. With `"simular": true`, change nothing |
| `aviso` | ignored; `puente:listo` means every mod has been read |

The common forms: `puente:recurso` (stored in a block or player), `puente:valor_jugador` (a player's amount),
`puente:estado_lugar` (a place's amount), `puente:valor_objeto` (what items are worth) and `puente:suceso` (an event).

The template keeps its amount in memory only, so it is lost on closing the game. Your mod should save its own.

## 3. Join it to others (one rule)

A file in `data/<your_mod>/puente/reglas/`. This one gives calm on eating:

    {"al_ocurrir": "puente:consumir", "suma": {"mi_mod:calma": 5}}

And this one makes the converter block trade 10 energy for 1 of your resource (`mi_mod:mana`, a `puente:recurso`):

    {"convierte": "puente:energia", "en": "mi_mod:mana", "da": [10, 1]}

Ready to use: `puente:energia` (energy), `puente:vida` (health), `puente:comida` (food), `puente:niveles` (levels),
`fluido:<id>`, `objeto:<id>`; and the events `puente:matar` (kill), `puente:romper` (break), `puente:consumir` (eat or
drink) and `puente:fabricar` (craft). A rule that names a missing mod waits, with no error. Players can add rules or
switch them off.

## 4. Connect a mod that does not know Puente (one file)

Many blocks store a number: water, heat, fuel… An **adapter** turns it into an amount that rules can use.

1. Look at the block in the game and type `/puente look`. It lists its numbers. Use the machine and look again: the one that changed is yours.
2. Create `data/<your_mod>/puente/adaptadores/agua.json`. The keys are in Spanish: `nombre` (name), `bloques` (blocks),
   `dato` (which number), `max` (how much fits):

       {"nombre": "Crucible water", "bloques": ["other_mod:crucible"], "dato": "Water", "max": 1000}

3. Now `<your_mod>:agua` works in a rule.

If the block does not store the number while empty, add `"si_falta": 0` (value when missing). A number inside another uses
a dot: `"Tank.Level"`. If the other mod keeps putting its own number back, the adapter turns itself off and `/puente` says so.

It also works for what the player carries. Instead of `bloques`, say where it comes from:

- `"de": "marcador"`: a `/scoreboard` objective; `dato` is its name. `{"nombre": "Mana", "de": "marcador", "dato": "mana", "max": 100}`
- `"de": "jugador"`: the loose data many mods leave on each player (`NeoForgeData`).

Players can do all of it **by tapping** (with cheats on): Options → Mods → Puente → Config → “Connect data”, or `/puente connect`.
It shows what the block you look at stores and what you carry. Use the thing and open it again: what changed is on top, in yellow.
Tap it, pick a name and how much fits, and it shows up in the converter or in the player mechanics.
A mod that only keeps its numbers inside itself (no objective, no visible data) cannot be read: that one has to talk to Puente (part 2).

Players can also do it with commands (operators only) while looking at the block: `/puente adapt Water water 1000` creates
`mio:water`, and `/puente unadapt water` removes it.

## 5. The converter screen

Touch the converter with your hand. It shows each possible trade between the block behind and the one in front, how much
there is, and whether it is working.

- **Yes / No** turns it on or off in that converter only.
- **Suggestions** (cheats on): ready-made trades between those two blocks. Tap “Use” and that is it.
  “Fair price” comes from what each thing costs to make, also with other mods' machines; “Rough price”, from how much fits in the block.
- **New conversion** (cheats on): choose what gives and what gets. If the price is known, the numbers fill in
  by themselves; change them with − and +, and tap “Create”.
  It works in every converter. To give a new item, carry it; for a liquid, carry its bucket.
- **Remove** deletes a conversion you made.

## 6. The player mechanics screen

It joins what each player carries (mana, thirst, health, food, levels…). Open it with `/puente player`, or in Options → Mods → Puente →
Config → **Player mechanics**. The top line shows how much you have of each thing.

- **New** (with cheats on): choose **When** it happens (every so often, while you sneak, or on any mod's event), what it **Takes**, what it
  **Gives** (effects too, such as Speed) and, if you like, **Only if** you have more or less of something. The whole rule is written below.
- **Yes / No** turns a rule on or off, and **Remove** deletes your own. Rules work for every player.

Your mod does not have to do anything: offering its amount (`"donde": "jugador"`) or announcing its event is enough.

## 7. Touch buttons for the mods' keys

A phone has no keyboard. Options → Mods → Puente → Config → **Touch buttons** lists every key your mods use:

1. Leave on **Yes** the ones you want as a button and tap **Save**.
2. In the game's touch controls menu choose the **Puente** layout. It is a copy of yours plus those buttons, and you can move them there.

To remove them, choose your own layout again: Puente never changes it. After changing something and saving, choose **Puente** again.
A key two mods share is a single button. Keys with no binding, or that need two at once, must be set in Controls first.
A mod with more than 8 keys starts without buttons.

If you make a mod: register your keys and name them in the language file (`key.my_mod.my_key`, ending in the key's own id). Puente finds them by itself.

## 8. Check it in the game

| Command | What it tells |
|---|---|
| `/puente` | your mod should be under “Yes”; under “No” it says why |
| `/puente mechanics` | your amounts, events and values |
| `/puente rules` | each rule: running, waiting or wrong, and why |
| `/puente auto` | what it tagged and which recipes it worked out |
| `/puente why tin` | the reason for each item |

Players can also use `/puente link`, `/puente convert` and `/puente remove` to edit their own rules.

The whole list is in `sunrise-mods/puente-conexiones.txt`. Try your mod **without** Puente too.

## Common mistakes

- **Ids without your mod in front.** Always `mi_mod:thing`, except the `id` of each piece of data (`calma`).
- **Asking for data too soon.** Wait for the `puente:listo` notice.
- **Calling Puente while holding a `Mutex`.** It can freeze the game; let go of it first.
- **Using `unwrap` on what another mod sends.** Do not trust it.
- **Changing what others use.** If the old form stops working, raise the first version number; if you only add, the second.
