//! A feature's union (std's `targetsAndToolsNeedGrouping`, as an extrude adding with the default merge scope)
//! joins the new body only to the bodies it touches. Bodies that only touch those stay apart: the V72 enclosure
//! (asib/papr-enclosure-featurescript, generated/v72_enclosure.fs) adds its filter socket to the cover sitting on
//! the case, and Onshape keeps the cover and the case separate parts.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

// A case, a cover lying on it, and a block apart from both; a boss extruded up from the cover's top, adding with
// the default scope. The boss joins the cover; the case and the block stay as they were.
export function probe() returns array
{
    var context = newContextWithDefaults(millimeter);
    fCuboid(context, makeId("case"), { "corner1" : vector(0, 0, 0) * millimeter, "corner2" : vector(10, 10, 10) * millimeter });
    fCuboid(context, makeId("cover"), { "corner1" : vector(0, 0, 10) * millimeter, "corner2" : vector(10, 10, 12) * millimeter });
    fCuboid(context, makeId("block"), { "corner1" : vector(20, 0, 0) * millimeter, "corner2" : vector(25, 5, 5) * millimeter });
    const sketch = newSketchOnPlane(context, makeId("sketch"), { "sketchPlane" : plane(vector(0, 0, 12) * millimeter, vector(0, 0, 1), vector(1, 0, 0)) });
    skCircle(sketch, "boss", { "center" : vector(5, 5) * millimeter, "radius" : 2 * millimeter });
    skSolve(sketch);
    extrude(context, makeId("boss"), { "entities" : qSketchRegion(makeId("sketch")), "endBound" : BoundingType.BLIND,
                "depth" : 3 * millimeter, "operationType" : NewBodyOperationType.ADD });
    var volumes = [];
    for (var b in evaluateQuery(context, qBodyType(qEverything(EntityType.BODY), BodyType.SOLID)))
        volumes = append(volumes, roundToPrecision(evVolume(context, { "entities" : b }) / millimeter ^ 3, 3));
    // The cover keeps its identity: qCreatedBy finds it, boss and all.
    const cover = evaluateQuery(context, qCreatedBy(makeId("cover"), EntityType.BODY));
    return [sort(volumes, function(x, y) { return x - y; }), size(cover),
            size(cover) == 1 ? roundToPrecision(evVolume(context, { "entities" : cover[0] }) / millimeter ^ 3, 3) : -1];
}
"#;

#[test]
fn a_feature_union_joins_only_the_bodies_the_new_one_touches() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("grouped_union.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // The block (125), the case (1000) and the cover with the boss (200 + 12π); the cover found by its creator.
    assert_eq!(found.unwrap(), "[ [ 125 , 237.699 , 1000 ] , 1 , 237.699 ]");
}
