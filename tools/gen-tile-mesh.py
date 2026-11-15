import json, struct, os
base='/tmp/mjassets/mahjong_assets/production/3d/assets/tiles/riichi_default/'
g=json.load(open(base+'riichi_tile_default.gltf'))
binb=open(base+'riichi_tile_default.bin','rb').read()
def acc(i):
    a=g['accessors'][i]; bv=g['bufferViews'][a['bufferView']]
    off=bv.get('byteOffset',0)+a.get('byteOffset',0)
    n=a['count']; comps={'VEC3':3,'VEC2':2,'SCALAR':1}[a['type']]
    ct=a['componentType']
    fmt='<'+('f'*comps if ct==5126 else ('H' if ct==5123 else ('B' if ct==5121 else 'I')))
    sz=struct.calcsize(fmt)
    vals=[struct.unpack_from(fmt,binb,off+k*sz) for k in range(n)]
    return vals
pos=acc(0); nrm=acc(1); uv=acc(2); idx=[v[0] for v in acc(3)]
W,H,T=0.026,0.036,0.020
sx=W/0.021; sy=H/0.028; sz=T/0.0165
# 绕 x 轴 +90°：(x,y,z) → (x, -z, y)。必须是**旋转**而不是交换轴，
# 交换两个轴会让行列式为 -1（镜像），三角形绕序反过来，牌面就被背面剔除了。
def tf(p):
    x,y,z=p
    return (x*sx, -z*sy, y*sz)      # 原 z 长边 → -y；原 y 厚度 → +z
def tn(n):
    x,y,z=n
    return (x, -z, y)
P=[tf(p) for p in pos]; N=[tn(n) for n in nrm]; UV=[list(u) for u in uv]
body=[]; face=[]; back=[]
for k in range(0,len(idx),3):
    tri=idx[k:k+3]
    nz=[N[i][2] for i in tri]   # 牌面法线：原 y（厚度）→ 新 z
    if all(v>0.9 for v in nz): face.append(tri)
    elif all(v<-0.9 for v in nz): back.append(tri)
    else: body.append(tri)
def emit(name, tris, remap_uv):
    vs=sorted({i for t in tris for i in t})
    remap={v:i for i,v in enumerate(vs)}
    ps=[P[i] for i in vs]; ns=[N[i] for i in vs]
    us=[(0.5+(P[i][0]/W), 0.5-(P[i][1]/H)) if remap_uv else UV[i] for i in vs]
    is_=[remap[i] for t in tris for i in t]
    def arr(vals, n):
        if n == 1:
            rows=[str(int(v)) for v in vals]
        else:
            rows=['[' + ', '.join(f'{x:.5}' for x in v) + ']' for v in vals]
        return '[\n    ' + ',\n    '.join(rows) + '\n]'
    return f'''
pub const {name}_POSITIONS: [[f32; 3]; {len(ps)}] = {arr(ps,3)};
pub const {name}_NORMALS: [[f32; 3]; {len(ns)}] = {arr(ns,3)};
pub const {name}_UVS: [[f32; 2]; {len(us)}] = {arr(us,2)};
pub const {name}_INDICES: [u32; {len(is_)}] = {arr(is_,1)};
'''
out = '''//! 牌身网格：来自 amenoasa/mahjong_assets 的圆角牌模型（CC BY 4.0，作者 gondolyr），
//! 由 `tools/gen-tile-mesh.py` 转换：按法线拆成 正面 / 背面 / 侧身 三组，
//! 尺寸从 21×16.5×28 mm 缩放到 PLAN 规定的 26×36×20 mm，牌面朝 +z。
//!
//! 不要手改这个文件 —— 改生成脚本重跑。

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

fn build(positions: &[[f32; 3]], normals: &[[f32; 3]], uvs: &[[f32; 2]], indices: &[u32]) -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions.to_vec())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals.to_vec())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs.to_vec())
        .with_inserted_indices(Indices::U32(indices.to_vec()))
}
''' + emit('BODY', body, False) + emit('FACE', face, True) + emit('BACK', back, False) + '''
pub fn body_mesh() -> Mesh { build(&BODY_POSITIONS, &BODY_NORMALS, &BODY_UVS, &BODY_INDICES) }
pub fn face_mesh() -> Mesh { build(&FACE_POSITIONS, &FACE_NORMALS, &FACE_UVS, &FACE_INDICES) }
pub fn back_mesh() -> Mesh { build(&BACK_POSITIONS, &BACK_NORMALS, &BACK_UVS, &BACK_INDICES) }
'''
open('crates/majiang-app/src/tile_mesh.rs','w').write(out)
print('body',len(body),'face',len(face),'back',len(back))
