//! Bodies stay in the order they were made, whatever is done to them since, and a body cut apart lives on as its
//! largest piece.
//!
//! The V72 enclosure (asib/papr-enclosure-featurescript, generated/v72_enclosure.fs) names its parts by their order
//! in `qCreatedBy` of the feature that made them. One extrude makes eight inserts; later features move four of them,
//! then the other four. Onshape has the eight in the order extruded. Here an operation took out each body it changed
//! and added what the body became at the end of the list, so the last moved came last and sixteen inserts and screws
//! carried each other's names. And a slot cuts the blower mounting plate in two: Onshape's first half is the larger,
//! where the first here was whichever OCCT gave first.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

// Each solid's volume, in the order the query finds them.
function volumes(context is Context, q is Query) returns array
{
    var found = [];
    for (var b in evaluateQuery(context, qBodyType(q, BodyType.SOLID)))
        found = append(found, roundToPrecision(evVolume(context, { "entities" : b }) / millimeter ^ 3, 2));
    return found;
}

function block(context is Context, name is string, x is number, width is number)
{
    fCuboid(context, makeId(name), { "corner1" : vector(x, 0, 0) * millimeter, "corner2" : vector(x + width, 10, 10) * millimeter });
}

// Three blocks 10, 20 and 30 wide, of 1000, 2000 and 3000 mm³.
export function probe() returns array
{
    var context = newContextWithDefaults(millimeter);
    block(context, "a", 0, 10);
    block(context, "b", 20, 20);
    block(context, "c", 50, 30);
    const all = qEverything(EntityType.BODY);
    var found = [volumes(context, all)];
    // The first moved, then filleted, then cut by a pocket (975.59 after the fillet, 850.59 after the cut).
    opTransform(context, makeId("move"), { "bodies" : qCreatedBy(makeId("a"), EntityType.BODY), "transform" : transform(vector(0, 30, 0) * millimeter) });
    found = append(found, volumes(context, all));
    opFillet(context, makeId("fillet"), { "entities" : qCreatedBy(makeId("a"), EntityType.EDGE), "radius" : 1 * millimeter });
    fCuboid(context, makeId("pocket"), { "corner1" : vector(2, 32, 5) * millimeter, "corner2" : vector(7, 37, 10) * millimeter });
    opBoolean(context, makeId("cut"), { "tools" : qCreatedBy(makeId("pocket"), EntityType.BODY), "targets" : qCreatedBy(makeId("a"), EntityType.BODY),
                "operationType" : BooleanOperationType.SUBTRACTION });
    found = append(found, volumes(context, all));
    // The second cut in two by a slot 2 wide, 5 from its start: pieces of 500 and 1300.
    fCuboid(context, makeId("slot"), { "corner1" : vector(25, -1, -1) * millimeter, "corner2" : vector(27, 11, 11) * millimeter });
    opBoolean(context, makeId("split"), { "tools" : qCreatedBy(makeId("slot"), EntityType.BODY), "targets" : qCreatedBy(makeId("b"), EntityType.BODY),
                "operationType" : BooleanOperationType.SUBTRACTION });
    found = append(found, volumes(context, all));
    // And the third by a slot 26 from its start: pieces of 2600 and 200.
    fCuboid(context, makeId("slot2"), { "corner1" : vector(76, -1, -1) * millimeter, "corner2" : vector(78, 11, 11) * millimeter });
    opBoolean(context, makeId("split2"), { "tools" : qCreatedBy(makeId("slot2"), EntityType.BODY), "targets" : qCreatedBy(makeId("c"), EntityType.BODY),
                "operationType" : BooleanOperationType.SUBTRACTION });
    return append(found, volumes(context, all));
}
"#;

#[test]
fn bodies_keep_the_order_they_were_made() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("body_order.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // As made; the first still first once moved, and once filleted and cut; the second where it was as its larger
    // piece, the smaller a new body after the third; and likewise the third's, whichever end the larger is at.
    assert_eq!(
        found.unwrap(),
        "[ [ 1000 , 2000 , 3000 ] , [ 1000 , 2000 , 3000 ] , [ 850.59 , 2000 , 3000 ] , \
         [ 850.59 , 1300 , 3000 , 500 ] , [ 850.59 , 1300 , 2600 , 500 , 200 ] ]"
    );
}
