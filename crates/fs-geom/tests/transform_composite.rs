//! Transforming a composite part moves the bodies it holds. The V72 enclosure (asib/papr-enclosure-featurescript,
//! generated/v72_enclosure.fs) derives a board of 117 imported parts, places them, makes them one closed composite
//! part ("REF MODULE - XH-M609"), and later shifts the board by transforming that composite (UL05, by -30.5 and -1
//! mm). Onshape's parts list has every part of the board shifted. Here the composite's own shape was moved and then
//! put back to what its bodies made, so the board stayed 30.5 mm off its posts.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

function lowCorners(context is Context, q is Query) returns array
{
    var found = [];
    for (var b in evaluateQuery(context, q))
    {
        const corner = evBox3d(context, { "topology" : b, "tight" : true }).minCorner;
        found = append(found, [roundToPrecision(corner[0] / millimeter, 3), roundToPrecision(corner[1] / millimeter, 3)]);
    }
    return found;
}

// Three blocks along x. The first two make a closed composite part, and that with the third an open one. The closed
// one is moved 5 along y, as the Transform feature moves what is picked; then the open one 100 along x.
export function probe() returns array
{
    var context = newContextWithDefaults(millimeter);
    for (var i = 0; i < 3; i += 1)
        fCuboid(context, makeId("block" ~ i), { "corner1" : vector(20 * i, 0, 0) * millimeter, "corner2" : vector(20 * i + 10, 10, 10) * millimeter });
    const blocks = qUnion([qCreatedBy(makeId("block0"), EntityType.BODY), qCreatedBy(makeId("block1"), EntityType.BODY),
                qCreatedBy(makeId("block2"), EntityType.BODY)]);
    opCreateCompositePart(context, makeId("pair"), { "bodies" : qUnion([qCreatedBy(makeId("block0"), EntityType.BODY),
                    qCreatedBy(makeId("block1"), EntityType.BODY)]), "closed" : true });
    const pair = qCreatedBy(makeId("pair"), EntityType.BODY);
    opCreateCompositePart(context, makeId("all"), { "bodies" : qUnion([pair, qCreatedBy(makeId("block2"), EntityType.BODY)]) });
    var found = [];
    opTransform(context, makeId("shift"), { "bodies" : qOwnerBody(pair), "transform" : transform(vector(0, 5, 0) * millimeter) });
    found = append(found, lowCorners(context, blocks));
    found = append(found, lowCorners(context, pair));
    opTransform(context, makeId("shiftAll"), { "bodies" : qCreatedBy(makeId("all"), EntityType.BODY), "transform" : transform(vector(100, 0, 0) * millimeter) });
    found = append(found, lowCorners(context, blocks));
    return append(found, size(evaluateQuery(context, qEverything(EntityType.BODY))));
}
"#;

#[test]
fn a_transformed_composite_part_moves_its_bodies() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("transform_composite.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // The pair's two blocks 5 along y and the third where it was, the composite with them; then all three 100
    // along x, the open composite holding the closed one. The bodies stay the three blocks, two composites and the
    // context's three planes and origin.
    assert_eq!(
        found.unwrap(),
        "[ [ [ 0 , 5 ] , [ 20 , 5 ] , [ 40 , 0 ] ] , [ [ 0 , 5 ] ] , [ [ 100 , 5 ] , [ 120 , 5 ] , [ 140 , 0 ] ] , 9 ]"
    );
}
