//! A mate connector's axis is its z axis, whether the connector is given as its body or as its vertex. The Transform
//! feature takes a rotation axis as a vertex when a mate connector is picked, and asks `evAxis` for its line: the
//! PAPR enclosure's V72 (asib/papr-enclosure-featurescript, generated/v72_enclosure.fs, UL08) turns a board about a
//! mate connector at the origin. `evAxis` knew the body and not the vertex, so that feature failed with
//! CANNOT_RESOLVE_ENTITIES.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

function numbers(axis is Line) returns array
{
    var found = [];
    for (var i = 0; i < 3; i += 1)
        found = append(found, roundToPrecision(axis.origin[i] / millimeter, 3));
    for (var i = 0; i < 3; i += 1)
        found = append(found, roundToPrecision(axis.direction[i], 3));
    return found;
}

// A mate connector at (10, 20, 30) mm whose z axis is the world's x; then a block turned a quarter about it by the
// Transform feature, given the connector's vertex.
export function probe() returns array
{
    var context = newContextWithDefaults(millimeter);
    opMateConnector(context, makeId("connector"), { "coordSystem" : coordSystem(vector(10, 20, 30) * millimeter, vector(0, 1, 0), vector(1, 0, 0)), "owner" : qNothing() });
    const body = qCreatedBy(makeId("connector"), EntityType.BODY);
    const vertex = qCreatedBy(makeId("connector"), EntityType.VERTEX);
    var found = [numbers(evAxis(context, { "axis" : body })), numbers(evAxis(context, { "axis" : vertex }))];
    fCuboid(context, makeId("block"), { "corner1" : vector(10, 20, 30) * millimeter, "corner2" : vector(15, 22, 31) * millimeter });
    transform(context, makeId("turn"), { "entities" : qCreatedBy(makeId("block"), EntityType.BODY), "transformType" : TransformType.ROTATION,
                "transformAxis" : vertex, "angle" : 90 * degree, "oppositeDirection" : false, "makeCopy" : false });
    const bounds = evBox3d(context, { "topology" : qCreatedBy(makeId("block"), EntityType.BODY), "tight" : true });
    var corners = [];
    for (var corner in [bounds.minCorner, bounds.maxCorner])
        for (var i = 0; i < 3; i += 1)
            corners = append(corners, roundToPrecision(corner[i] / millimeter, 3));
    return append(found, corners);
}
"#;

#[test]
fn a_mate_connector_s_vertex_gives_its_axis() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("mate_connector_axis.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // The same line through the connector along x from its body and from its vertex; and the block, 2 along y and 1
    // along z, turned about that line: its y now along z, its z along -y.
    assert_eq!(
        found.unwrap(),
        "[ [ 10 , 20 , 30 , 1 , 0 , 0 ] , [ 10 , 20 , 30 , 1 , 0 , 0 ] , [ 10 , 19 , 30 , 15 , 20 , 32 ] ]"
    );
}
