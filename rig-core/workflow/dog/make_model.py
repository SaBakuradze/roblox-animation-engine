"""Makes the example model: a dog from 25 loose blocks, no rig.  blender -b --python dog/make_model.py"""
import bpy, math, os
from mathutils import Matrix
bpy.ops.wm.read_factory_settings(use_empty=True)
TAN, BROWN, BLACK, RED = (.43, .19, .06), (.16, .06, .02), (.01, .01, .01), (.58, .02, .02)
def block(name, x, y, z, w, d, h, color, tilt=0):
    """x = the dog's left, y = back (it faces -Y), z = up, in studs. tilt: degrees about X."""
    bpy.ops.mesh.primitive_cube_add(size=1); o = bpy.context.object; o.name = name
    o.data.transform(Matrix.Diagonal((w, d, h, 1)))
    o.matrix_world = Matrix.Translation((x, y, z)) @ Matrix.Rotation(math.radians(tilt), 4, "X")
    m = bpy.data.materials.get(str(color)) or bpy.data.materials.new(str(color)); m.diffuse_color = (*color, 1); o.data.materials.append(m)
block("Belly", 0, 0, 3.2, 1.8, 3.6, 1.6, TAN); block("Chest", 0, -1.5, 3.5, 1.9, 1.2, 1.9, BROWN)
block("Collar", 0, -2, 4.3, 1.3, 1.2, .4, RED); block("Skull", 0, -2.4, 5, 1.5, 1.5, 1.4, TAN)
block("Snout", 0, -3.4, 4.7, .8, .9, .5, BROWN); block("JawBlock", 0, -3.3, 4.35, .7, .8, .2, BROWN)
for s, k in (("L", 1), ("R", -1)):
    block(f"Eye_{s}", k*.4, -3.16, 5.2, .25, .05, .25, BLACK); block(f"EarBlock_{s}", k*.65, -2.3, 5.9, .35, .2, .7, BROWN)
    block(f"FrontThigh_{s}", k*.7, -1.25, 2.1, .55, .6, 1.3, TAN, -15); block(f"FrontShin_{s}", k*.7, -1.25, 1, .45, .45, 1.2, TAN, 15); block(f"FrontFoot_{s}", k*.7, -1.5, .2, .6, .8, .4, BROWN)
    block(f"HindThigh_{s}", k*.7, 1.35, 2.1, .65, .75, 1.4, TAN, 20); block(f"HindShin_{s}", k*.7, 1.45, 1, .45, .45, 1.2, TAN, -18); block(f"HindFoot_{s}", k*.7, 1.1, .2, .6, .8, .4, BROWN)
block("TailA", 0, 2.1, 3.85, .35, 1, .35, TAN, 25); block("TailB", 0, 2.85, 4.25, .3, .95, .3, TAN, 30); block("TailC", 0, 3.5, 4.75, .25, .95, .25, BROWN, 45)
bpy.context.preferences.filepaths.save_version = 0
bpy.ops.wm.save_as_mainfile(filepath=os.path.join(os.path.dirname(os.path.abspath(__file__)), "dog.blend"))
