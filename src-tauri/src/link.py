# Asset Library link: brings in the models and materials you send from Asset Library.
# It only reads the folder below, and stops when Blender closes.
import json
import os
import sys

import bpy
from mathutils import Vector

INBOX = __INBOX__
FRESH = "asset-library-fresh" in sys.argv
KEY = "asset_library_link"


def bounds(objects):
    pts = [o.matrix_world @ Vector(c) for o in objects if o.type in {"MESH", "CURVE", "SURFACE", "FONT", "META"} for c in o.bound_box]
    if not pts:
        return None
    return Vector(map(min, zip(*pts))), Vector(map(max, zip(*pts)))


def import_model(path):
    ext = os.path.splitext(path)[1].lower()
    if ext in {".glb", ".gltf"}:
        bpy.ops.import_scene.gltf(filepath=path)
    elif ext == ".fbx":
        try:
            bpy.ops.wm.fbx_import(filepath=path)
        except AttributeError:
            bpy.ops.import_scene.fbx(filepath=path)
    elif ext == ".obj":
        bpy.ops.wm.obj_import(filepath=path)
    elif ext == ".blend":
        with bpy.data.libraries.load(path, link=False) as (src, dst):
            dst.objects = src.objects
        for o in dst.objects:
            if o is not None:
                bpy.context.scene.collection.objects.link(o)
    else:
        raise RuntimeError("Blender can't open " + ext + " files")


def make_material(name, files):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    tree = mat.node_tree
    bsdf = next(n for n in tree.nodes if n.type == "BSDF_PRINCIPLED")
    kinds = {f["kind"] for f in files}

    def inp(*names):
        return next(bsdf.inputs[n] for n in names if n in bsdf.inputs)

    for row, f in enumerate(files):
        kind = f["kind"]
        if kind in {"height", "ao"} or (kind == "normaldx" and "normal" in kinds):
            continue
        tex = tree.nodes.new("ShaderNodeTexImage")
        tex.location = (-900, 500 - row * 300)
        tex.image = bpy.data.images.load(f["path"], check_existing=True)
        if kind not in {"color", "emissive"}:
            try:
                tex.image.colorspace_settings.name = "Non-Color"
            except TypeError:
                pass
        color = tex.outputs["Color"]
        if kind == "color":
            tree.links.new(color, inp("Base Color"))
            if f.get("alpha"):
                tree.links.new(tex.outputs["Alpha"], inp("Alpha"))
        elif kind == "rough":
            tree.links.new(color, inp("Roughness"))
        elif kind == "metal":
            tree.links.new(color, inp("Metallic"))
        elif kind == "opacity":
            tree.links.new(color, inp("Alpha"))
        elif kind == "emissive":
            tree.links.new(color, inp("Emission Color", "Emission"))
            inp("Emission Strength").default_value = 1
        elif kind == "arm":
            sep = tree.nodes.new("ShaderNodeSeparateColor")
            sep.location = (-560, tex.location.y)
            tree.links.new(color, sep.inputs[0])
            if "rough" not in kinds:
                tree.links.new(sep.outputs[1], inp("Roughness"))
            if "metal" not in kinds:
                tree.links.new(sep.outputs[2], inp("Metallic"))
        elif kind in {"normal", "normaldx"}:
            if kind == "normaldx":
                # DirectX maps point green the other way.
                sep, flip, com = (tree.nodes.new(t) for t in ("ShaderNodeSeparateColor", "ShaderNodeMath", "ShaderNodeCombineColor"))
                flip.operation = "SUBTRACT"
                flip.inputs[0].default_value = 1
                tree.links.new(color, sep.inputs[0])
                tree.links.new(sep.outputs[0], com.inputs[0])
                tree.links.new(sep.outputs[1], flip.inputs[1])
                tree.links.new(flip.outputs[0], com.inputs[1])
                tree.links.new(sep.outputs[2], com.inputs[2])
                color = com.outputs[0]
            bump = tree.nodes.new("ShaderNodeNormalMap")
            bump.location = (-300, tex.location.y)
            tree.links.new(color, bump.inputs["Color"])
            tree.links.new(bump.outputs["Normal"], inp("Normal"))
    return mat


def add_plane(name, mat, files):
    size = next((bpy.data.images.load(f["path"], check_existing=True).size[:] for f in files), (1, 1))
    ratio = size[0] / size[1] if size[0] and size[1] else 1
    x, y = (1, 1 / ratio) if ratio >= 1 else (ratio, 1)
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata([(-x, -y, 0), (x, -y, 0), (x, y, 0), (-x, y, 0)], [], [(0, 1, 2, 3)])
    uv = mesh.uv_layers.new(name="UVMap")
    for loop, co in zip(uv.data, [(0, 0), (1, 0), (1, 1), (0, 1)]):
        loop.uv = co
    mesh.materials.append(mat)
    bpy.context.scene.collection.objects.link(bpy.data.objects.new(name, mesh))


def run_job(job):
    """Brings everything in, side by side from the 3D cursor. Returns the problems it met."""
    if bpy.context.view_layer.objects.active and bpy.context.mode != "OBJECT":
        bpy.ops.object.mode_set(mode="OBJECT")
    cursor = bpy.context.scene.cursor.location.copy()
    chosen = [o for o in bpy.context.selected_objects if o.type == "MESH"]
    items, problems, everything, edge = job["items"], [], [], None
    for item in items:
        before = set(bpy.data.objects)
        try:
            if item["kind"] == "model":
                for f in item["files"]:
                    import_model(f["path"])
            else:
                mat = make_material(item["name"], item["files"])
                if item["kind"] == "material" and chosen:
                    for o in chosen:
                        if o.material_slots:
                            o.material_slots[o.active_material_index].material = mat
                        else:
                            o.data.materials.append(mat)
                    continue
                add_plane(item["name"], mat, item["files"])
        except Exception as e:
            problems.append(item["name"] + ": " + str(e).strip())
            continue
        new = [o for o in bpy.data.objects if o not in before]
        bpy.context.view_layer.update()
        move = cursor.copy()
        box = bounds(new)
        if box and len(items) > 1:
            width = box[1].x - box[0].x
            move.x = (cursor.x - width / 2 if edge is None else edge) - box[0].x
            edge = move.x + box[1].x + width * 0.15
        for o in new:
            if o.parent not in new:
                o.location += move
        everything += new
    if everything:
        bpy.context.view_layer.update()
        for o in bpy.context.selected_objects:
            o.select_set(False)
        for o in everything:
            if o.name in bpy.context.view_layer.objects:
                o.select_set(True)
                bpy.context.view_layer.objects.active = o
    return problems


def view():
    windows = bpy.context.window_manager.windows
    for w in windows:
        for a in w.screen.areas:
            if a.type == "VIEW_3D":
                return {"window": w, "area": a, "region": next(r for r in a.regions if r.type == "WINDOW")}
    return {"window": windows[0]}


def describe():
    """Keeps this Blender's open file up to date with what Asset Library shows when choosing."""
    marker = getattr(sys, KEY, None)
    if not marker:
        return
    count = len(bpy.data.objects)
    text = "%s\nBlender %d.%d, %d object%s" % (os.path.basename(bpy.data.filepath) or "Unsaved file", *bpy.app.version[:2], count, "" if count == 1 else "s")
    if text != getattr(sys, KEY + "_text", None):
        marker.seek(0)
        marker.truncate()
        marker.write(text)
        marker.flush()
        setattr(sys, KEY + "_text", text)


def tick():
    global FRESH
    describe()
    try:
        jobs = sorted(n for n in os.listdir(INBOX) if n.endswith(".json"))
    except OSError:
        return 2.0
    for name in jobs:
        # A job can be addressed to one Blender, as <time>-<process id>.json.
        target = name[:-5].partition("-")[2]
        if target and target != str(os.getpid()):
            continue
        path = os.path.join(INBOX, name)
        taken = path + ".taken"
        try:
            os.rename(path, taken)  # Only one open Blender gets each job.
            with open(taken, encoding="utf-8") as f:
                job = json.load(f)
            os.remove(taken)
        except (OSError, ValueError):
            continue
        where = view()
        with bpy.context.temp_override(**where):
            if FRESH and not bpy.data.filepath:
                cube = bpy.data.objects.get("Cube")
                if cube and cube.type == "MESH" and len(cube.data.vertices) == 8:
                    bpy.data.objects.remove(cube)
            problems = run_job(job)
            if FRESH and "area" in where:
                where["area"].spaces.active.shading.type = "MATERIAL"
                bpy.ops.view3d.view_selected()
            FRESH = False
            bpy.ops.ed.undo_push(message="Add from Asset Library")
            if problems:
                bpy.context.window_manager.popup_menu(
                    lambda self, _: [self.layout.label(text=p[:150]) for p in problems], title="Asset Library couldn't add everything", icon="ERROR"
                )
    return 0.5


def register():
    # Kept on sys: Blender empties driver_namespace when a file is opened.
    if bpy.app.background or getattr(sys, KEY, None):
        return
    os.makedirs(INBOX, exist_ok=True)
    # Windows won't delete a file that's open, which is how Asset Library knows this Blender is running.
    setattr(sys, KEY, open(os.path.join(INBOX, str(os.getpid()) + ".open"), "w", encoding="utf-8"))
    setattr(sys, KEY + "_text", None)
    bpy.app.timers.register(tick, first_interval=0.5, persistent=True)


def unregister():
    if bpy.app.timers.is_registered(tick):
        bpy.app.timers.unregister(tick)
    f = getattr(sys, KEY, None)
    if f:
        f.close()
        setattr(sys, KEY, None)


if __name__ == "__main__":
    register()
