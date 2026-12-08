//! A solid with a loop that has collapsed onto a line is read whole. Each rivet of a tact switch on one of the PAPR
//! enclosure's boards (asib/papr-enclosure-featurescript) is a dome whose surface stops 1 µm short of its axis,
//! closed there by a flat face. Onshape's STEP export writes the loop between the two as a closed B-spline whose
//! five poles go to and fro between two points 6 µm apart: a line 2 µm long, run both ways. OCCT's reader makes a
//! periodic curve of two poles of it, which its healing throws on, so the switch's body kept none of the healing:
//! its round faces had no seams, and its four domes were lost, 0.84 mm³ of its 109.69 mm³ and the top 0.4 mm of its
//! box. Onshape has the body's 47 faces. Here the loop is read as the rim of the dome's surface, which it lies on.
//!
//! `tests/data/rivet_collapsed_loop.step`, in metres, written as Onshape writes such a body: a frustum from radius
//! 0.5 mm at the origin to 1 µm at z 0.4 mm. Its side has two loops and no seam, and the loop round its tip is the
//! collapsed one.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

function mm(v is Vector) returns array
{
    return [roundToPrecision(v[0] / millimeter, 3), roundToPrecision(v[1] / millimeter, 3), roundToPrecision(v[2] / millimeter, 3)];
}

// The imported bodies: each one's type, face count, box corners and volume.
export function probe(element is string) returns array
{
    var context = newContextWithDefaults(millimeter);
    opImportForeign(context, makeId("import"), { "blobData" : { "elementId" : element } });
    var found = [];
    for (var b in evaluateQuery(context, qCreatedBy(makeId("import"), EntityType.BODY)))
    {
        const bounds = evBox3d(context, { "topology" : b, "tight" : true });
        found = append(found, [size(evaluateQuery(context, qBodyType(b, BodyType.SOLID))) == 1 ? "solid" : "not solid",
                    size(evaluateQuery(context, qOwnedByBody(b, EntityType.FACE))), mm(bounds.minCorner), mm(bounds.maxCorner),
                    roundToPrecision(evVolume(context, { "entities" : b }) / millimeter ^ 3, 4)]);
    }
    return found;
}
"#;

#[test]
fn a_collapsed_loop_is_read_as_its_surface_s_rim() {
    let found = run_with_large_stack(move || {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/rivet_collapsed_loop.step");
        fs_geom::uploads::register("rivet", &file);
        let mut engine = fs_geom::engine();
        let module = engine.load_source("import_collapsed_loop.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe(\"rivet\"))")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    })
    .unwrap();
    // The frustum's three faces: its base, its side and its tip. Its volume is pi * 0.4 / 3 * (0.5^2 + 0.5 * 0.001 +
    // 0.001^2) mm^3.
    assert_eq!(found, "[ [ solid , 3 , [ -0.5 , -0.5 , 0 ] , [ 0.5 , 0.5 , 0.4 ] , 0.1049 ] ]");
}
