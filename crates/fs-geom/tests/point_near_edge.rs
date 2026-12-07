//! `qContainsPoint` finds an edge the point lies within a micrometre of when nothing lies within 10 nm of it. Onshape
//! names edges by points taken from its own curves, and where curved faces cross, each kernel traces the curve to
//! its own precision. The BT30 socket of the V72 enclosure (asib/papr-enclosure-featurescript, generated/
//! bt30_native_socket.fs, N11) chamfers 22 edges named so; OCCT's run 12 to 200 nm from four of the points, so
//! those four edges weren't found and the chamfer was asked for 18.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

// A 10 mm cube's edges through points on its top front edge, and 5 nm, 200 nm and 2 µm above its middle.
export function probe() returns array
{
    var context = newContextWithDefaults(millimeter);
    fCuboid(context, makeId("cube"), { "corner1" : vector(0, 0, 0) * millimeter, "corner2" : vector(10, 10, 10) * millimeter });
    var found = [];
    for (var above in [0, 5e-6, 2e-4, 2e-3])
    {
        const edges = evaluateQuery(context, qContainsPoint(qEverything(EntityType.EDGE), vector(5, 0, 10 + above) * millimeter));
        found = append(found, size(edges));
    }
    // A corner's three edges all pass within a micrometre of a point 200 nm from it.
    found = append(found, size(evaluateQuery(context, qContainsPoint(qEverything(EntityType.EDGE), vector(0, 0, 10 + 2e-4) * millimeter))));
    // The cube's faces that the edge bounds are found by the same point, as a point on the edge finds them.
    const faces = qOwnedByBody(qCreatedBy(makeId("cube"), EntityType.BODY), EntityType.FACE);
    return append(found, size(evaluateQuery(context, qContainsPoint(faces, vector(5, 0, 10 + 2e-4) * millimeter))));
}
"#;

#[test]
fn a_point_a_fraction_of_a_micrometre_off_an_edge_finds_it() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("point_near_edge.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // On the edge, 5 nm off it and 200 nm off it: the edge. 2 µm off it: nothing. Near the corner: its three edges.
    // The two faces the edge bounds.
    assert_eq!(found.unwrap(), "[ 1 , 1 , 1 , 0 , 3 , 2 ]");
}
