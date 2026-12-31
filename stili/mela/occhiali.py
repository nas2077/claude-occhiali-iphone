# Foto da studio degli occhiali. Modello: Tobi1chi/OpenRayneo (Apache 2.0), rayneo-io.glb.
# blender -b --python occhiali.py -- modello.glb cartella giri|prova
import bpy,sys,math
from mathutils import Vector
a=sys.argv[sys.argv.index('--')+1:]
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=a[0])
sc=bpy.context.scene
ms=[o for o in bpy.data.objects if o.type=='MESH']
pt=[o.matrix_world@Vector(c) for o in ms for c in o.bound_box]
lo=Vector([min(p[i] for p in pt) for i in range(3)]); hi=Vector([max(p[i] for p in pt) for i in range(3)])
print('BOX',lo,hi)
perno=bpy.data.objects.new('perno',None); sc.collection.objects.link(perno); perno.location=((lo.x+hi.x)/2,(lo.y+hi.y)/2,(lo.z+hi.z)/2)
bpy.context.view_layer.update()
for o in bpy.data.objects:
    if o.parent is None and o is not perno: o.parent=perno; o.matrix_parent_inverse=perno.matrix_world.inverted()
perno.location=(0,0,0)
for m in bpy.data.materials:
    b=m.node_tree.nodes.get('Principled BSDF')
    if not b: continue
    if 'waveguide' in m.name:
        b.inputs['Alpha'].default_value=.10; b.inputs['Roughness'].default_value=.02; b.inputs['Base Color'].default_value=(.75,.88,.95,1); b.inputs['Metallic'].default_value=0
    if 'magnesium' in m.name: b.inputs['Metallic'].default_value=1; b.inputs['Roughness'].default_value=.33; b.inputs['Base Color'].default_value=(.045,.05,.062,1)
    if 'titanium' in m.name: b.inputs['Metallic'].default_value=1; b.inputs['Roughness'].default_value=.28; b.inputs['Base Color'].default_value=(.42,.43,.46,1)
    if 'silicone' in m.name: b.inputs['Alpha'].default_value=.45
def luce(n,loc,sx,sy,w,c=(1,1,1)):
    l=bpy.data.lights.new(n,'AREA'); l.shape='RECTANGLE'; l.size=sx; l.size_y=sy; l.energy=w; l.color=c
    o=bpy.data.objects.new(n,l); sc.collection.objects.link(o); o.location=loc; o.rotation_euler=(Vector((0,0,0))-o.location).to_track_quat('-Z','Y').to_euler()
luce('sopra',(0,-.12,.55),.7,.35,5)
luce('sx',(-.55,-.35,.12),.12,.6,3.4,(.93,.96,1))
luce('dx',(.5,-.25,.22),.16,.5,2.6)
luce('dietro',(0,.5,.3),.8,.12,3.2)
luce('fronte',(0,-.7,-.12),.9,.06,.8)
w=bpy.data.worlds.new('w'); sc.world=w; w.use_nodes=True; w.node_tree.nodes['Background'].inputs[0].default_value=(.8,.84,.9,1); w.node_tree.nodes['Background'].inputs[1].default_value=.22
cam=bpy.data.cameras.new('c'); cam.lens=82; co=bpy.data.objects.new('c',cam); sc.collection.objects.link(co); sc.camera=co
co.location=(0,-.545,.085); co.rotation_euler=(Vector((0,0,-.004))-co.location).to_track_quat('-Z','Y').to_euler()
sc.render.engine='CYCLES'; sc.render.film_transparent=True; sc.view_settings.view_transform='AgX'; sc.view_settings.look='AgX - Medium High Contrast'
pr=bpy.context.preferences.addons['cycles'].preferences
try:
    pr.compute_device_type='OPTIX'; pr.get_devices()
    for d in pr.devices: d.use=True
    sc.cycles.device='GPU'
except Exception as e: print('CPU',e)
sc.cycles.samples=96; sc.cycles.use_denoising=True; sc.render.use_persistent_data=True
sc.render.image_settings.file_format='PNG'; sc.render.image_settings.color_mode='RGBA'
if a[2] in ('latog','latos'):
    if a[2]=='latos':
        for n_,e in (('sopra',4),('sx',6),('dx',5),('dietro',9),('fronte',.3)): bpy.data.lights[n_].energy=e
    co.location=(0,-.5,.03); cam.lens=95; co.rotation_euler=(Vector((0,0,0))-co.location).to_track_quat('-Z','Y').to_euler()
    fr=[(82,a[2])]; sc.render.resolution_x,sc.render.resolution_y=1000,560
elif a[2]=='prova': fr=[(-28,'p0'),(0,'p1'),(35,'p2')]; sc.render.resolution_x,sc.render.resolution_y=900,520
elif a[2]=='lente': # vista da chi li porta: una lente sola, vuota
    for o in bpy.data.objects:
        if any(k in o.name for k in ('blade','earpiece','clear lens','silicone','saddle','nose pad')): o.hide_render=True
    cam.lens=172; co.location=(.0362,.2,.0008); co.rotation_euler=(math.radians(90),0,math.pi); perno.location=(0,(hi.y-lo.y)/2*-1,0)
    fr=[(0,'lente')]; sc.render.resolution_x,sc.render.resolution_y=1800,1240
elif a[2].startswith('eroe'): # ritratti grandi, chiaro (trasparente) e scuro (in studio)
    alto='alto' in a[2]; scuro='scuro' in a[2]; q=float(a[3]) if len(a)>3 else 1
    perno.rotation_mode='YXZ'
    sc.render.resolution_x,sc.render.resolution_y=int(1180*q),int(1500*q)
    if scuro:
        for n,e in (('sopra',2.2),('sx',5.5),('dx',1.2),('dietro',6),('fronte',.15)): bpy.data.lights[n].energy=e
        w.node_tree.nodes['Background'].inputs[1].default_value=.03; sc.render.film_transparent=False
        def piano(loc,rot,sz):
            bpy.ops.mesh.primitive_plane_add(size=sz,location=loc,rotation=rot); o=bpy.context.object; m=bpy.data.materials.new('f'); m.use_nodes=True; b=m.node_tree.nodes['Principled BSDF']; b.inputs['Base Color'].default_value=(.02,.02,.024,1); b.inputs['Roughness'].default_value=.42; o.data.materials.append(m)
        piano((0,.9,0),(math.radians(90),0,0),6)
        l=bpy.data.lights.new('alone','SPOT'); l.energy=9; l.spot_size=math.radians(62); l.spot_blend=1; o=bpy.data.objects.new('alone',l); sc.collection.objects.link(o); o.location=(.02,.35,.12); o.rotation_euler=(math.radians(90),0,0)
    co.location=(0,-.36,.02); cam.lens=62; co.rotation_euler=(Vector((0,0,0))-co.location).to_track_quat('-Z','Y').to_euler()
    A=[float(x) for x in a[4].split(',')]; cam.lens=A[3]; perno.rotation_euler=[math.radians(x) for x in A[:3]]; perno.location=(A[4],0,A[5]); bpy.context.view_layer.update(); L=bpy.data.objects['L clear lens' if A[2]<0 else 'R clear lens']; F=sum((L.matrix_world@Vector(c) for c in L.bound_box),Vector())/8
    cam.dof.use_dof=True; cam.dof.focus_distance=(F-co.location).length*.985; cam.dof.aperture_fstop=5
    sc.cycles.samples=200
    fr=[]
    sc.render.filepath=a[1]+'/'+a[2]+'.png'; bpy.ops.render.render(write_still=True)
else:
    if a[2]=='giriscuri':
        for n_,e in (('sopra',4),('sx',6),('dx',5),('dietro',9),('fronte',.3)): bpy.data.lights[n_].energy=e
    n=37; fr=[(-54+i*3,('s' if a[2]=='giriscuri' else 'g')+'%02d'%i) for i in range(n)]; sc.render.resolution_x,sc.render.resolution_y=1200,690
for g,nome in fr:
    perno.rotation_euler=(0,0,math.radians(g)); sc.render.filepath=a[1]+'/'+nome+'.png'; bpy.ops.render.render(write_still=True)
