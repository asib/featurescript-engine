// Cutting a mesh body (an imported STL: triangles, no surfaces) with a solid tool.
//
// OCCT's booleans work on surfaces and crash on a body without any, so the cut is made on the triangles. The tool
// must be convex with flat faces (a block, as a section view cuts with): the mesh's triangles are clipped against
// the tool's planes, and each plane that cuts the mesh is capped with the mesh's section there, as far as the
// tool's face reaches.

#include "occt/src/lib.rs.h"
#include "occt/cpp/internal.h"

#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakePolygon.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRep_Builder.hxx>
#include <ElSLib.hxx>
#include <Poly_Triangulation.hxx>
#include <Standard_Failure.hxx>
#include <TopLoc_Location.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <gp_Pln.hxx>

#include <algorithm>
#include <array>
#include <cmath>
#include <map>
#include <unordered_map>
#include <vector>

namespace occt {

namespace {

// The side of a plane with `normal . p <= offset` is the tool's. `faces` are the tool's faces in that plane.
struct Side {
  gp_XYZ normal;
  double offset;
  TopoDS_Compound faces;
};

struct Triangle {
  int a, b, c;
};

// Points by where they are: the one within a few nanometres of a place, if there is one.
struct Places {
  static constexpr double cell = 1e-8;
  std::map<std::array<long long, 3>, std::vector<int>> cells;
  static std::array<long long, 3> cell_of(const gp_XYZ &p) {
    return {static_cast<long long>(std::floor(p.X() / cell)), static_cast<long long>(std::floor(p.Y() / cell)),
            static_cast<long long>(std::floor(p.Z() / cell))};
  }
  void add(const gp_XYZ &p, int point) { cells[cell_of(p)].push_back(point); }
  int at(const std::vector<gp_XYZ> &points, const gp_XYZ &p) const {
    const std::array<long long, 3> c = cell_of(p);
    for (long long x = c[0] - 1; x <= c[0] + 1; ++x)
      for (long long y = c[1] - 1; y <= c[1] + 1; ++y)
        for (long long z = c[2] - 1; z <= c[2] + 1; ++z) {
          const auto found = cells.find({x, y, z});
          if (found == cells.end()) continue;
          for (int point : found->second)
            if ((points[point] - p).Modulus() < cell / 2) return point;
        }
    return -1;
  }
};

// A mesh being cut: its points, shared by the triangles that meet at them.
struct Cutting {
  std::vector<gp_XYZ> points;
  std::vector<Side> sides;
  // Where an edge between two points crosses a side: one point, whichever triangle asks.
  std::map<std::array<int, 3>, int> crossings;

  double beyond(int point, int side) const { return sides[side].normal.Dot(points[point]) - sides[side].offset; }
  bool within(int point, int side) const { return beyond(point, side) <= 0.0; }

  // The point where the edge from `a` to `b`, one within the side and one beyond, crosses it. A point lying on
  // the side is that crossing.
  int crossing(int a, int b, int side) {
    const int low = std::min(a, b), high = std::max(a, b);
    const double at_low = beyond(low, side), at_high = beyond(high, side);
    if (at_low == 0.0) return low;
    if (at_high == 0.0) return high;
    const auto found = crossings.find({low, high, side});
    if (found != crossings.end()) return found->second;
    const double along = at_low / (at_low - at_high);
    points.push_back(points[low] + (points[high] - points[low]) * along);
    const int made = static_cast<int>(points.size()) - 1;
    crossings[{low, high, side}] = made;
    return made;
  }

  // A convex polygon's parts within a side and beyond it.
  void split(const std::vector<int> &polygon, int side, std::vector<int> &inside, std::vector<int> &outside) {
    const auto add = [](std::vector<int> &to, int point) {
      if (to.empty() || to.back() != point) to.push_back(point);
    };
    inside.clear();
    outside.clear();
    for (size_t i = 0; i < polygon.size(); ++i) {
      const int here = polygon[i], next = polygon[(i + 1) % polygon.size()];
      const bool here_within = within(here, side);
      add(here_within ? inside : outside, here);
      if (here_within != within(next, side)) {
        const int at = crossing(here, next, side);
        add(inside, at);
        add(outside, at);
      }
    }
    for (std::vector<int> *part : {&inside, &outside})
      if (part->size() > 1 && part->front() == part->back()) part->pop_back();
  }
};

// A convex polygon as triangles round its first point.
void fan(const std::vector<int> &polygon, std::vector<Triangle> &out) {
  for (size_t i = 1; i + 1 < polygon.size(); ++i)
    if (polygon[0] != polygon[i] && polygon[i] != polygon[i + 1] && polygon[i + 1] != polygon[0])
      out.push_back({polygon[0], polygon[i], polygon[i + 1]});
}

// A face of triangles and no surface.
TopoDS_Face mesh_face(const std::vector<gp_XYZ> &points, const std::vector<Triangle> &triangles) {
  std::unordered_map<int, int> local;
  std::vector<int> used;
  for (const Triangle &t : triangles)
    for (int point : {t.a, t.b, t.c})
      if (local.emplace(point, static_cast<int>(used.size()) + 1).second) used.push_back(point);
  Handle(Poly_Triangulation) mesh =
      new Poly_Triangulation(static_cast<int>(used.size()), static_cast<int>(triangles.size()), Standard_False);
  for (size_t i = 0; i < used.size(); ++i) mesh->SetNode(static_cast<int>(i) + 1, gp_Pnt(points[used[i]]));
  for (size_t i = 0; i < triangles.size(); ++i)
    mesh->SetTriangle(static_cast<int>(i) + 1,
                      Poly_Triangle(local[triangles[i].a], local[triangles[i].b], local[triangles[i].c]));
  TopoDS_Face face;
  BRep_Builder().MakeFace(face, mesh);
  return face;
}

// The triangles in pieces: those joined through shared points, in the order the first of each comes.
std::vector<std::vector<Triangle>> pieces_of(const std::vector<Triangle> &triangles, size_t point_count) {
  std::vector<int> group(point_count);
  for (size_t i = 0; i < point_count; ++i) group[i] = static_cast<int>(i);
  const auto first = [&](int n) {
    while (group[n] != n) n = group[n] = group[group[n]];
    return n;
  };
  for (const Triangle &t : triangles) {
    const int a = first(t.a);
    group[first(t.b)] = a;
    group[first(t.c)] = a;
  }
  std::unordered_map<int, size_t> piece_of;
  std::vector<std::vector<Triangle>> pieces;
  for (const Triangle &t : triangles) {
    const auto found = piece_of.emplace(first(t.a), pieces.size());
    if (found.second) pieces.emplace_back();
    pieces[found.first->second].push_back(t);
  }
  return pieces;
}

// The tool's sides: the plane of each of its faces, facing out of the tool. Throws unless the faces are flat and
// the tool lies within every one of them, which makes it convex.
std::vector<Side> sides_of(const TopoDS_Shape &tool) {
  std::vector<Side> sides;
  for (TopExp_Explorer face(tool, TopAbs_FACE); face.More(); face.Next()) {
    const BRepAdaptor_Surface surface(TopoDS::Face(face.Current()));
    if (surface.GetType() != GeomAbs_Plane) throw std::invalid_argument("a mesh is cut only by a tool with flat faces");
    const gp_Pln plane = surface.Plane();
    gp_XYZ normal = plane.XAxis().Direction().XYZ().Crossed(plane.YAxis().Direction().XYZ());
    if (face.Current().Orientation() == TopAbs_REVERSED) normal.Reverse();
    const double offset = normal.Dot(plane.Location().XYZ());
    // Faces in one plane are one side: clipped against once, and capped once.
    Side *same = nullptr;
    for (Side &side : sides)
      if ((side.normal - normal).Modulus() < 1e-9 && std::abs(side.offset - offset) < 1e-9) same = &side;
    if (same == nullptr) {
      TopoDS_Compound faces;
      BRep_Builder().MakeCompound(faces);
      sides.push_back({normal, offset, faces});
      same = &sides.back();
    }
    BRep_Builder().Add(same->faces, face.Current());
  }
  if (sides.size() < 4) throw std::invalid_argument("a mesh is cut only by a solid tool");
  for (TopExp_Explorer vertex(tool, TopAbs_VERTEX); vertex.More(); vertex.Next()) {
    const gp_XYZ at = BRep_Tool::Pnt(TopoDS::Vertex(vertex.Current())).XYZ();
    for (const Side &side : sides)
      if (side.normal.Dot(at) - side.offset > 1e-7) throw std::invalid_argument("a mesh is cut only by a convex tool");
  }
  return sides;
}

// The closed outlines where a side's plane cuts the mesh, each a ring of points: anticlockwise round the mesh's
// material seen from outside the tool, clockwise round a hole in it.
std::vector<std::vector<int>> section(Cutting &cutting, const std::vector<Triangle> &triangles, int side) {
  // Each triangle the plane crosses gives a stretch, from one crossing to the next with the material on its left.
  std::unordered_map<int, int> next;
  const gp_XYZ &normal = cutting.sides[side].normal;
  for (const Triangle &t : triangles) {
    const int corners[3] = {t.a, t.b, t.c};
    const bool within[3] = {cutting.within(t.a, side), cutting.within(t.b, side), cutting.within(t.c, side)};
    if (within[0] == within[1] && within[1] == within[2]) continue;
    int ends[2], found = 0;
    for (int i = 0; i < 3 && found < 2; ++i)
      if (within[i] != within[(i + 1) % 3]) ends[found++] = cutting.crossing(corners[i], corners[(i + 1) % 3], side);
    if (found < 2 || ends[0] == ends[1]) continue;
    const gp_XYZ outward =
        (cutting.points[t.b] - cutting.points[t.a]).Crossed(cutting.points[t.c] - cutting.points[t.a]);
    const gp_XYZ along = cutting.points[ends[1]] - cutting.points[ends[0]];
    if (along.Dot(normal.Crossed(outward)) > 0.0)
      next[ends[0]] = ends[1];
    else
      next[ends[1]] = ends[0];
  }
  std::vector<std::vector<int>> rings;
  while (!next.empty()) {
    std::vector<int> ring;
    int at = next.begin()->first;
    for (auto step = next.find(at); step != next.end(); step = next.find(at)) {
      ring.push_back(at);
      at = step->second;
      next.erase(step);
    }
    // A ring that doesn't come back to its start is of a mesh that isn't closed there.
    if (at != ring.front()) throw std::invalid_argument("a mesh is cut only where it is closed");
    if (ring.size() >= 3) rings.push_back(std::move(ring));
  }
  return rings;
}

// The caps of one side: the flat faces closing the mesh where the side's plane cut it, as triangles facing along
// `facing` (1: out of the tool, -1: into it). The mesh's section is made into faces, each outline with the holes
// inside it, and where any of it lies past the tool's own face it is trimmed to that face. Each cap's triangles are
// added to `caps` as a piece. A cap's corners are the points of the rim it closes (`places` finds them), so the
// body's faces share their points along a cut and a later cut finds the body closed; other points are added.
void cap(Cutting &cutting, Places &places, const std::vector<std::vector<int>> &rings, int side, double facing,
         std::vector<std::vector<Triangle>> &caps) {
  const Side &on = cutting.sides[side];
  // OCCT's tolerances are sized for millimetres; the work is done at that scale.
  const double scale = 1000.0;
  const gp_Pln plane(gp_Pnt(on.normal * (on.offset * scale)), gp_Dir(on.normal));
  const auto flat = [&](int point) {
    double u, v;
    ElSLib::Parameters(plane, gp_Pnt(cutting.points[point] * scale), u, v);
    return gp_XY(u, v);
  };
  // Twice the area an outline goes round anticlockwise.
  const auto turn = [&](const std::vector<int> &ring) {
    double sum = 0;
    for (size_t i = 0; i < ring.size(); ++i) sum += flat(ring[i]).Crossed(flat(ring[(i + 1) % ring.size()]));
    return sum;
  };
  const auto holds = [&](const std::vector<int> &ring, const gp_XY &p) {
    bool inside = false;
    for (size_t i = 0, j = ring.size() - 1; i < ring.size(); j = i++) {
      const gp_XY a = flat(ring[i]), b = flat(ring[j]);
      if ((a.Y() > p.Y()) != (b.Y() > p.Y()) && p.X() < (b.X() - a.X()) * (p.Y() - a.Y()) / (b.Y() - a.Y()) + a.X())
        inside = !inside;
    }
    return inside;
  };
  std::vector<double> turns;
  for (const auto &ring : rings) turns.push_back(turn(ring));
  const auto wire = [&](const std::vector<int> &ring) {
    BRepBuilderAPI_MakePolygon polygon;
    for (int point : ring) polygon.Add(ElSLib::Value(flat(point).X(), flat(point).Y(), plane));
    polygon.Close();
    if (!polygon.IsDone()) throw std::invalid_argument("a mesh's section couldn't be outlined");
    return polygon.Wire();
  };
  BRep_Builder builder;
  TopoDS_Compound faces;
  builder.MakeCompound(faces);
  bool past = false;
  for (size_t outer = 0; outer < rings.size(); ++outer) {
    if (turns[outer] <= 0) continue;
    BRepBuilderAPI_MakeFace face(plane, wire(rings[outer]), Standard_True);
    // A hole is in the smallest outline round it.
    for (size_t hole = 0; hole < rings.size(); ++hole) {
      if (turns[hole] >= 0 || !holds(rings[outer], flat(rings[hole][0]))) continue;
      bool nearer = false;
      for (size_t other = 0; other < rings.size() && !nearer; ++other)
        nearer = other != outer && turns[other] > 0 && turns[other] < turns[outer] &&
                 holds(rings[other], flat(rings[hole][0]));
      if (!nearer) face.Add(wire(rings[hole]));
    }
    if (!face.IsDone()) throw std::invalid_argument("a mesh's section couldn't be faced");
    builder.Add(faces, face.Face());
    for (int point : rings[outer])
      for (size_t other = 0; other < cutting.sides.size() && !past; ++other)
        past = static_cast<int>(other) != side && cutting.beyond(point, static_cast<int>(other)) > 0.0;
  }
  TopoDS_Shape capping = faces;
  if (past) {
    // Some of the section lies past the tool's face: keep what the face covers.
    gp_Trsf up;
    up.SetScale(gp_Pnt(0, 0, 0), scale);
    const TopoDS_Shape face = BRepBuilderAPI_Transform(on.faces, up, Standard_True).Shape();
    BRepAlgoAPI_Common common(faces, face);
    if (!common.IsDone()) throw std::invalid_argument("a mesh's section couldn't be trimmed to the tool's face");
    capping = common.Shape();
  }
  for (TopExp_Explorer face(capping, TopAbs_FACE); face.More(); face.Next()) {
    BRepMesh_IncrementalMesh(face.Current(), 0.01, Standard_False, 0.5, Standard_False);
    TopLoc_Location location;
    const Handle(Poly_Triangulation) mesh = BRep_Tool::Triangulation(TopoDS::Face(face.Current()), location);
    if (mesh.IsNull()) throw std::invalid_argument("a mesh's section couldn't be filled");
    std::vector<int> node(mesh->NbNodes());
    for (int i = 1; i <= mesh->NbNodes(); ++i) {
      const gp_XYZ at = mesh->Node(i).Transformed(location.Transformation()).XYZ() / scale;
      int point = places.at(cutting.points, at);
      if (point < 0) {
        cutting.points.push_back(at);
        point = static_cast<int>(cutting.points.size()) - 1;
        places.add(at, point);
      }
      node[i - 1] = point;
    }
    // The triangles go anticlockwise seen along the cap's own normal; which way that points is found, not assumed.
    std::vector<Triangle> triangles;
    for (int i = 1; i <= mesh->NbTriangles(); ++i) {
      int a, b, c;
      mesh->Triangle(i).Get(a, b, c);
      Triangle t{node[a - 1], node[b - 1], node[c - 1]};
      if (t.a == t.b || t.b == t.c || t.c == t.a) continue;
      const gp_XYZ &pa = cutting.points[t.a], &pb = cutting.points[t.b], &pc = cutting.points[t.c];
      if ((pb - pa).Crossed(pc - pa).Dot(on.normal) * facing < 0.0) std::swap(t.b, t.c);
      triangles.push_back(t);
    }
    if (!triangles.empty()) caps.push_back(std::move(triangles));
  }
}

}  // namespace

// A mesh body without what lies inside a tool, or (`keep_inside`) with only that: a body of triangles, with a face
// for each piece left of each of the mesh's faces and a flat face for each cut the tool's faces made. Onshape cuts
// a mesh this way: the PAPR enclosure's section through its battery terminals cuts the battery scan off at a
// plane, leaving a solid of two faces, the scan below the plane and the flat cut. Returns the mesh itself when the
// tool takes nothing from it, and a shape with no faces when nothing is left. Throws for a tool that isn't a convex
// solid with flat faces.
std::unique_ptr<Shape> mesh_cut(const Shape &mesh, const Shape &tool, bool keep_inside) {
  Cutting cutting;
  cutting.sides = sides_of(tool.shape);
  // The mesh's triangles, over points shared wherever their coordinates are the same.
  std::map<std::array<double, 3>, int> point_at;
  std::vector<Triangle> triangles;
  // The face each triangle is of: a face stays a face of its own, however it is cut.
  std::vector<int> face_of;
  int face_count = 0;
  bool closed = false;
  for (TopExp_Explorer solid(mesh.shape, TopAbs_SOLID); solid.More(); solid.Next()) closed = true;
  for (TopExp_Explorer face(mesh.shape, TopAbs_FACE); face.More(); face.Next()) {
    TopLoc_Location location;
    const Handle(Poly_Triangulation) part = BRep_Tool::Triangulation(TopoDS::Face(face.Current()), location);
    if (part.IsNull()) throw std::invalid_argument("a mesh's face has no triangles");
    std::vector<int> points(part->NbNodes());
    for (int i = 1; i <= part->NbNodes(); ++i) {
      const gp_XYZ at = part->Node(i).Transformed(location.Transformation()).XYZ();
      const auto found = point_at.emplace(std::array<double, 3>{at.X(), at.Y(), at.Z()},
                                          static_cast<int>(cutting.points.size()));
      if (found.second) cutting.points.push_back(at);
      points[i - 1] = found.first->second;
    }
    for (int i = 1; i <= part->NbTriangles(); ++i) {
      int a, b, c;
      part->Triangle(i).Get(a, b, c);
      if (face.Current().Orientation() == TopAbs_REVERSED) std::swap(b, c);
      const Triangle t{points[a - 1], points[b - 1], points[c - 1]};
      if (t.a == t.b || t.b == t.c || t.c == t.a) continue;
      triangles.push_back(t);
      face_of.push_back(face_count);
    }
    ++face_count;
  }
  const int side_count = static_cast<int>(cutting.sides.size());
  // What is kept of each triangle: outside the tool, what lies beyond any side; inside it, what lies within all.
  std::vector<std::vector<Triangle>> kept(face_count);
  bool changed = false;
  std::vector<int> polygon, inside, outside;
  for (size_t index = 0; index < triangles.size(); ++index) {
    const Triangle &t = triangles[index];
    std::vector<Triangle> &kept_here = kept[face_of[index]];
    bool clear = false, whole = true;
    for (int side = 0; side < side_count; ++side) {
      const int beyond = !cutting.within(t.a, side) + !cutting.within(t.b, side) + !cutting.within(t.c, side);
      clear = clear || beyond == 3;
      whole = whole && beyond == 0;
    }
    if (clear || whole) {
      if (clear != keep_inside)
        kept_here.push_back(t);
      else
        changed = true;
      continue;
    }
    changed = true;
    polygon = {t.a, t.b, t.c};
    for (int side = 0; side < side_count && polygon.size() >= 3; ++side) {
      cutting.split(polygon, side, inside, outside);
      if (!keep_inside) fan(outside, kept_here);
      polygon = inside;
    }
    if (keep_inside) fan(polygon, kept_here);
  }
  // A side whose plane crosses the mesh is capped where the tool's face lies in the mesh.
  std::vector<std::vector<Triangle>> caps;
  if (closed) {
    Places places;
    for (size_t point = 0; point < cutting.points.size(); ++point) places.add(cutting.points[point], static_cast<int>(point));
    for (int side = 0; side < side_count; ++side) {
      const size_t before = cutting.points.size();
      const auto rings = section(cutting, triangles, side);
      for (size_t point = before; point < cutting.points.size(); ++point) places.add(cutting.points[point], static_cast<int>(point));
      if (rings.empty()) continue;
      try {
        cap(cutting, places, rings, side, keep_inside ? 1.0 : -1.0, caps);
      } catch (const Standard_Failure &failure) {
        throw std::invalid_argument(std::string("a mesh's section couldn't be capped: ") + failure.GetMessageString());
      }
    }
  }
  // A tool that takes nothing from the mesh and cuts no face of it leaves the mesh as it was.
  if (!changed && caps.empty()) return wrap(mesh.shape);
  // A cut of what is kept leaves its cap; a tool inside the mesh's material leaves only caps, which make a void in
  // the mesh, or, keeping the inside, the tool's own shape. Without anything kept, a cut outside has left nothing.
  bool any = false;
  for (const auto &of_face : kept) any = any || !of_face.empty();
  BRep_Builder builder;
  TopoDS_Shell shell;
  builder.MakeShell(shell);
  for (const auto &of_face : kept)
    for (const auto &piece : pieces_of(of_face, cutting.points.size())) builder.Add(shell, mesh_face(cutting.points, piece));
  if (any || keep_inside)
    for (const auto &piece : caps) builder.Add(shell, mesh_face(cutting.points, piece));
  if (!closed || !TopExp_Explorer(shell, TopAbs_FACE).More()) return wrap(shell);
  shell.Closed(Standard_True);
  TopoDS_Solid solid;
  builder.MakeSolid(solid);
  builder.Add(solid, shell);
  return wrap(solid);
}

}  // namespace occt
