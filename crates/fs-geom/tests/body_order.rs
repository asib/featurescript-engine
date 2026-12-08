//! Bodies stay in the order they were made, whatever is done to them since; a body cut apart is gone, and its pieces
//! are new bodies, after every body there was.
//!
//! The V72 enclosure (asib/papr-enclosure-featurescript, generated/v72_enclosure.fs) names its parts by their order
//! in `qCreatedBy` of the feature that made them. One extrude makes eight inserts; later features move four of them,
//! then the other four. Onshape has the eight in the order extruded. Here an operation took out each body it changed
//! and added what the body became at the end of the list, so the last moved came last and sixteen inserts and screws
//! carried each other's names. And a slot cuts the blower mounting plate in two, whose halves V72 names by their
//! order.
//!
//! The orders expected here are Onshape's own, asked for on 2026-12-08 by running these operations in a
//! FeatureScript evaluation of a Part Studio (its context is thrown away afterwards). They replace a rule taken
//! from the mounting plate alone, that a body cut apart lives on, in its place, as its largest piece: Onshape lists
//! every piece after the bodies there were, and the smaller piece first as often as not.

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
    found = append(found, volumes(context, all));
    // A fourth block, of 500, made after the cuts.
    block(context, "d", 100, 5);
    return append(found, volumes(context, all));
}

// Each solid's name and the two corners of its box, in the order qEverything finds them.
function listed(context is Context) returns array
{
    var found = [];
    for (var b in evaluateQuery(context, qBodyType(qEverything(EntityType.BODY), BodyType.SOLID)))
    {
        const bounds = evBox3d(context, { "topology" : b });
        var corners = [];
        for (var corner in [bounds.minCorner, bounds.maxCorner])
            for (var i = 0; i < 3; i += 1)
                corners = append(corners, roundToPrecision(corner[i] / millimeter, 2));
        found = append(found, getProperty(context, { "entity" : b, "propertyType" : PropertyType.NAME }) ~ " " ~ toString(corners));
    }
    return found;
}

function named(context is Context, name is string, lo is array, hi is array)
{
    fCuboid(context, makeId(name), { "corner1" : vector(lo) * millimeter, "corner2" : vector(hi) * millimeter });
    setProperty(context, { "entities" : qCreatedBy(makeId(name), EntityType.BODY), "propertyType" : PropertyType.NAME, "value" : name });
}

// A block A from the origin to `extent`, then a block B beside it, then A cut by slabs, each given by its two
// corners; then a block C. With `height` instead, A is split by a plane across z at that height.
export function pieces(extent is array, slabs is array, height) returns array
{
    var context = newContextWithDefaults(millimeter);
    named(context, "A", [0, 0, 0], extent);
    named(context, "B", [100, 0, 0], [110, 10, 10]);
    if (height != undefined)
    {
        opPlane(context, makeId("plane"), { "plane" : plane(vector(0, 0, height) * millimeter, vector(0, 0, 1)), "width" : 50 * millimeter, "height" : 50 * millimeter });
        opSplitPart(context, makeId("split"), { "targets" : qCreatedBy(makeId("A"), EntityType.BODY), "tool" : qCreatedBy(makeId("plane"), EntityType.BODY) });
        opDeleteBodies(context, makeId("dropPlane"), { "entities" : qCreatedBy(makeId("plane"), EntityType.BODY) });
    }
    else
    {
        var tools = [];
        for (var i = 0; i < size(slabs); i += 1)
        {
            fCuboid(context, makeId("slab" ~ i), { "corner1" : vector(slabs[i][0]) * millimeter, "corner2" : vector(slabs[i][1]) * millimeter });
            tools = append(tools, qCreatedBy(makeId("slab" ~ i), EntityType.BODY));
        }
        opBoolean(context, makeId("cut"), { "tools" : qUnion(tools), "targets" : qCreatedBy(makeId("A"), EntityType.BODY), "operationType" : BooleanOperationType.SUBTRACTION });
    }
    named(context, "C", [200, 0, 0], [210, 10, 10]);
    return listed(context);
}

// A block A and a block B in a composite part, then A cut in two: the box of each body the composite holds (where
// it starts in x, and its span in z).
export function composite() returns array
{
    var context = newContextWithDefaults(millimeter);
    named(context, "A", [0, 0, 0], [10, 10, 30]);
    named(context, "B", [20, 0, 0], [30, 10, 30]);
    opCreateCompositePart(context, makeId("composite"), { "bodies" : qUnion([qCreatedBy(makeId("A"), EntityType.BODY), qCreatedBy(makeId("B"), EntityType.BODY)]), "closed" : false });
    fCuboid(context, makeId("slab"), { "corner1" : vector(-5, -5, 9) * millimeter, "corner2" : vector(15, 15, 10) * millimeter });
    opBoolean(context, makeId("cut"), { "tools" : qCreatedBy(makeId("slab"), EntityType.BODY), "targets" : qCreatedBy(makeId("A"), EntityType.BODY), "operationType" : BooleanOperationType.SUBTRACTION });
    var found = [];
    for (var member in evaluateQuery(context, qContainedInCompositeParts(qCreatedBy(makeId("composite"), EntityType.BODY))))
    {
        const bounds = evBox3d(context, { "topology" : member });
        found = append(found, [roundToPrecision(bounds.minCorner[0] / millimeter, 2), roundToPrecision(bounds.minCorner[2] / millimeter, 2), roundToPrecision(bounds.maxCorner[2] / millimeter, 2)]);
    }
    return found;
}
"#;

fn eval(call: &'static str) -> String {
    run_with_large_stack(move || {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("body_order.fs", SOURCE).unwrap();
        engine
            .eval(module, &format!("toString({call})"))
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    })
    .unwrap()
}

#[test]
fn bodies_keep_the_order_they_were_made() {
    // As made; the first still first once moved, and once filleted and cut; the second's pieces after the third, the
    // one at the lower end first though it is the smaller; the third's after those, its larger at the lower end;
    // and the block made last, last. Onshape gives these six lists.
    assert_eq!(
        eval("probe()"),
        "[ [ 1000 , 2000 , 3000 ] , [ 1000 , 2000 , 3000 ] , [ 850.59 , 2000 , 3000 ] , \
         [ 850.59 , 3000 , 500 , 1300 ] , [ 850.59 , 500 , 1300 , 2600 , 200 ] , \
         [ 850.59 , 500 , 1300 , 2600 , 200 , 500 ] ]"
    );
}

/// What `pieces` should list: B, A's pieces with these boxes in this order, then C.
fn expected(boxes: &[&str]) -> String {
    let mut all = vec!["B [ 100 , 0 , 0 , 110 , 10 , 10 ]".to_string()];
    all.extend(boxes.iter().map(|b| format!("A [ {b} ]")));
    all.push("C [ 200 , 0 , 0 , 210 , 10 , 10 ]".to_string());
    format!("[ {} ]", all.join(" , "))
}

#[test]
fn the_pieces_of_a_body_cut_apart_come_after_the_bodies_there_were() {
    // Each of these is an order Onshape gave. The pieces keep the body's name, come after B, which was there, and
    // before C, which wasn't.
    // A block 30 tall cut across z: the lower piece first, whether it is the larger or the smaller.
    assert_eq!(
        eval("pieces([10, 10, 30], [[[-5, -5, 20], [15, 15, 21]]], undefined)"),
        expected(&["0 , 0 , 0 , 10 , 10 , 20", "0 , 0 , 21 , 10 , 10 , 30"])
    );
    assert_eq!(
        eval("pieces([10, 10, 30], [[[-5, -5, 9], [15, 15, 10]]], undefined)"),
        expected(&["0 , 0 , 0 , 10 , 10 , 9", "0 , 0 , 10 , 10 , 10 , 30"])
    );
    // Cut twice across z: the two ends, then the middle, large or small.
    assert_eq!(
        eval("pieces([10, 10, 30], [[[-5, -5, 5], [15, 15, 6]], [[-5, -5, 15], [15, 15, 16]]], undefined)"),
        expected(&["0 , 0 , 0 , 10 , 10 , 5", "0 , 0 , 16 , 10 , 10 , 30", "0 , 0 , 6 , 10 , 10 , 15"])
    );
    assert_eq!(
        eval("pieces([10, 10, 30], [[[-5, -5, 3], [15, 15, 4]], [[-5, -5, 25], [15, 15, 26]]], undefined)"),
        expected(&["0 , 0 , 0 , 10 , 10 , 3", "0 , 0 , 26 , 10 , 10 , 30", "0 , 0 , 4 , 10 , 10 , 25"])
    );
    // A block 30 long cut across x, and one 30 deep cut across y: the piece at the lower end first.
    assert_eq!(
        eval("pieces([30, 10, 10], [[[9, -5, -5], [10, 15, 15]]], undefined)"),
        expected(&["0 , 0 , 0 , 9 , 10 , 10", "10 , 0 , 0 , 30 , 10 , 10"])
    );
    assert_eq!(
        eval("pieces([30, 10, 10], [[[20, -5, -5], [21, 15, 15]]], undefined)"),
        expected(&["0 , 0 , 0 , 20 , 10 , 10", "21 , 0 , 0 , 30 , 10 , 10"])
    );
    assert_eq!(
        eval("pieces([10, 30, 10], [[[-5, 20, -5], [15, 21, 15]]], undefined)"),
        expected(&["0 , 0 , 0 , 10 , 20 , 10", "0 , 21 , 0 , 10 , 30 , 10"])
    );
    // A corner cut off a block 30 square by two slabs: the block, then the corner, though the corner's box starts
    // where the block's does.
    assert_eq!(
        eval("pieces([30, 30, 10], [[[9, -5, -5], [10, 10, 15]], [[-5, 9, -5], [10, 10, 15]]], undefined)"),
        expected(&["0 , 0 , 0 , 30 , 30 , 10", "0 , 0 , 0 , 9 , 9 , 10"])
    );
    // Split by a plane across z: the lower piece first.
    assert_eq!(
        eval("pieces([10, 10, 30], [], 10)"),
        expected(&["0 , 0 , 0 , 10 , 10 , 10", "0 , 0 , 10 , 10 , 10 , 30"])
    );
    assert_eq!(
        eval("pieces([10, 10, 30], [], 20)"),
        expected(&["0 , 0 , 0 , 10 , 10 , 20", "0 , 0 , 20 , 10 , 10 , 30"])
    );
}

#[test]
fn a_composite_part_holds_every_piece_of_a_body_cut_apart() {
    // Onshape's composite of A and B, A then cut in two, holds B and both pieces of A.
    assert_eq!(eval("composite()"), "[ [ 20 , 0 , 30 ] , [ 0 , 0 , 9 ] , [ 0 , 10 , 30 ] ]");
}
