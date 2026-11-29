"""Render Plastic's original still-life source for the recipe preview.

Run with Blender in background mode: blender -b -t 4 -P this-file.py -- /path/to/still.png
No input assets are required. See recipe-sample.md for the video encode.
"""

import math
import sys

import bpy
from mathutils import Vector


def material(name, color, roughness, metallic=0):
    mat = bpy.data.materials.new(name)
    mat.diffuse_color = (*color, 1)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = (*color, 1)
    bsdf.inputs["Roughness"].default_value = roughness
    bsdf.inputs["Metallic"].default_value = metallic
    return mat


def primitive(add, name, location, scale, mat, bevel=0):
    add(location=location)
    obj = bpy.context.object
    obj.name = name
    obj.scale = scale
    obj.data.materials.append(mat)
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    if bevel:
        modifier = obj.modifiers.new("Soft machined edges", 'BEVEL')
        modifier.width, modifier.segments = bevel, 4
        obj.modifiers.new("Weighted normals", 'WEIGHTED_NORMAL')
    return obj


def light(name, location, target, power, color, width, height):
    data = bpy.data.lights.new(name, 'AREA')
    data.energy, data.color, data.shape = power, color, 'RECTANGLE'
    data.size, data.size_y = width, height
    obj = bpy.data.objects.new(name, data)
    bpy.context.collection.objects.link(obj)
    obj.location = location
    obj.rotation_euler = (Vector(target) - obj.location).to_track_quat('-Z', 'Y').to_euler()


bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.engine = 'CYCLES'
scene.cycles.device = 'CPU'
scene.cycles.samples = 16
scene.cycles.use_denoising = True
scene.render.resolution_x, scene.render.resolution_y = 1120, 630
scene.render.resolution_percentage = 100
scene.render.image_settings.file_format = 'PNG'
scene.view_settings.view_transform = 'AgX'
scene.world = bpy.data.worlds.new("Cool daylight fill")
scene.world.use_nodes = True
scene.world.node_tree.nodes.get("Background").inputs[0].default_value = (0.15, 0.20, 0.23, 1)
scene.world.node_tree.nodes.get("Background").inputs[1].default_value = 0.28

plaster = material("Blue limewash", (0.10, 0.19, 0.19), 0.88)
clay = material("Unglazed terracotta", (0.43, 0.137, 0.062), 0.56)
cream = material("Travertine", (0.58, 0.42, 0.25), 0.77)
charcoal = material("Anodised metal", (0.04, 0.06, 0.06), 0.32, 0.55)
bronze = material("Brushed brass", (0.46, 0.27, 0.08), 0.34, 0.72)

for mat, scale, strength in ((plaster, 48, 0.17), (clay, 96, 0.21), (cream, 34, 0.22)):
    nodes, links = mat.node_tree.nodes, mat.node_tree.links
    noise = nodes.new('ShaderNodeTexNoise')
    noise.inputs['Scale'].default_value = scale
    bump = nodes.new('ShaderNodeBump')
    bump.inputs['Distance'].default_value = 0.028
    bump.inputs['Strength'].default_value = strength
    links.new(noise.outputs['Fac'], bump.inputs['Height'])
    links.new(bump.outputs['Normal'], nodes.get('Principled BSDF').inputs['Normal'])

cube = bpy.ops.mesh.primitive_cube_add
cylinder = bpy.ops.mesh.primitive_cylinder_add
sphere = bpy.ops.mesh.primitive_uv_sphere_add
primitive(cube, "Backdrop", (0, 3.1, 2), (8, 0.18, 5), plaster)
primitive(cube, "Floor", (0, 0, -0.13), (8, 8, 0.12), plaster)
primitive(cube, "Stone plinth", (0.35, 0, 0.39), (1.55, 0.90, 0.40), cream, 0.095)

# A lathed vessel with a rolled lip and a visible interior, not a pattern or flat illustration.
profile = [(0.0, 0.80), (0.35, 0.80), (0.39, 0.83), (0.47, 0.98), (0.54, 1.25),
           (0.53, 1.50), (0.45, 1.71), (0.30, 1.86), (0.23, 1.94), (0.21, 2.10),
           (0.22, 2.15), (0.19, 2.16), (0.16, 2.12), (0.17, 1.95), (0.0, 1.87)]
segments = 96
verts = [(0.37 + r * math.cos(i * math.tau / segments),
          0.12 + r * math.sin(i * math.tau / segments), z)
         for r, z in profile for i in range(segments)]
faces = [(j * segments + i, j * segments + (i + 1) % segments,
          (j + 1) * segments + (i + 1) % segments, (j + 1) * segments + i)
         for j in range(len(profile) - 1) for i in range(segments)]
mesh = bpy.data.meshes.new("Vessel profile")
mesh.from_pydata(verts, [], faces)
vase = bpy.data.objects.new("Thrown vessel", mesh)
bpy.context.collection.objects.link(vase)
vase.data.materials.append(clay)
for polygon in mesh.polygons:
    polygon.use_smooth = True
vase.modifiers.new("Thrown form", 'SUBSURF').levels = 2

tray = primitive(cylinder, "Pressed metal tray", (-0.62, -0.39, 0.84), (0.43, 0.32, 0.05), charcoal, 0.035)
tray.rotation_euler.z = -0.14
for location, scale in [((-0.70, -0.41, 1.06), (0.19, 0.20, 0.17)),
                        ((-0.44, -0.47, 0.98), (0.11, 0.12, 0.09))]:
    obj = primitive(sphere, "Bronze casting", location, scale, bronze)
    for polygon in obj.data.polygons:
        polygon.use_smooth = True

light("Warm window", (-2.7, -1.5, 4.8), (0, 0, 0.8), 500, (1, 0.76, 0.55), 2.3, 3.2)
light("Cool bounce", (2.9, -1.2, 3.0), (0, 0, 1.1), 130, (0.48, 0.72, 1.0), 3.5, 4)
light("Vessel rim", (1.7, 1.6, 3.5), (0.3, 0, 1.2), 290, (1, 0.62, 0.35), 1, 2.6)

data = bpy.data.cameras.new("Still life")
camera = bpy.data.objects.new("Still life", data)
bpy.context.collection.objects.link(camera)
scene.camera = camera
camera.location = (3.5, -7.6, 3.35)
target = Vector((0.21, 0, 1.22))
camera.rotation_euler = (target - camera.location).to_track_quat('-Z', 'Y').to_euler()
data.lens = 54
data.dof.use_dof = True
data.dof.focus_distance = (target - camera.location).length
data.dof.aperture_fstop = 4
scene.render.filepath = sys.argv[sys.argv.index('--') + 1]
bpy.ops.render.render(write_still=True)
