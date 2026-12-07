//! An imported STEP assembly's solids come in where the assembly puts them, when the import flattens it. The PAPR
//! enclosure (asib/papr-enclosure-featurescript) derives a controller board that KiCad exported as an assembly: each
//! component's solids are written once, in the component's own coordinates, and the assembly places them, a
//! resistor's five times over. Uploaded "to Part Studios only", Onshape's import (its `flatten` set) brings each in
//! at its place: the enclosure names the board's parts by the corners Onshape gives them. Here every solid was read
//! once, where it was written, so the board's parts lay in a heap at the origin.
//!
//! An import that doesn't flatten still reads each solid once, as written.
//!
//! `tests/data/two_blocks_two_pins.step`, in metres: a 10 x 20 x 30 mm block named Body1, used at x 100 and, turned a
//! quarter about z, at y 50; and a pair of unnamed pins 5 apart (radius 2, 10 long), the pair used once, 100 up.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

function mm(v is Vector) returns array
{
    return [roundToPrecision(v[0] / millimeter, 2), roundToPrecision(v[1] / millimeter, 2), roundToPrecision(v[2] / millimeter, 2)];
}

// Each imported solid: its name, its box's corners and its volume.
export function probe(element is string, flatten is boolean) returns array
{
    var context = newContextWithDefaults(millimeter);
    opImportForeign(context, makeId("import"), { "blobData" : { "elementId" : element }, "flatten" : flatten });
    var found = [];
    for (var b in evaluateQuery(context, qBodyType(qCreatedBy(makeId("import"), EntityType.BODY), BodyType.SOLID)))
    {
        const bounds = evBox3d(context, { "topology" : b, "tight" : true });
        found = append(found, [getProperty(context, { "entity" : b, "propertyType" : PropertyType.NAME }), mm(bounds.minCorner),
                    mm(bounds.maxCorner), roundToPrecision(evVolume(context, { "entities" : b }) / millimeter ^ 3, 1)]);
    }
    return found;
}
"#;

fn probe(flatten: bool) -> String {
    run_with_large_stack(move || {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/two_blocks_two_pins.step");
        fs_geom::uploads::register("assembly", &file);
        let mut engine = fs_geom::engine();
        let module = engine.load_source("import_assembly.fs", SOURCE).unwrap();
        engine
            .eval(module, &format!("toString(probe(\"assembly\", {flatten}))"))
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    })
    .unwrap()
}

#[test]
fn a_flattened_assembly_s_solids_are_read_where_it_puts_them() {
    // The block at x 100, and turned at y 50 (its 20 mm along -x); the two pins 100 up, 5 apart.
    assert_eq!(
        probe(true),
        "[ [ Body1 , [ 100 , 0 , 0 ] , [ 110 , 20 , 30 ] , 6000 ] , [ Body1 , [ -20 , 50 , 0 ] , [ 0 , 60 , 30 ] , 6000 ] , \
         [ undefined , [ -2 , -2 , 100 ] , [ 2 , 2 , 110 ] , 125.7 ] , [ undefined , [ 3 , -2 , 100 ] , [ 7 , 2 , 110 ] , 125.7 ] ]"
    );
}

#[test]
fn an_assembly_not_flattened_is_read_as_written() {
    // The block and the pin, once each, at the origin.
    assert_eq!(
        probe(false),
        "[ [ Body1 , [ 0 , 0 , 0 ] , [ 10 , 20 , 30 ] , 6000 ] , [ undefined , [ -2 , -2 , 0 ] , [ 2 , 2 , 10 ] , 125.7 ] ]"
    );
}
