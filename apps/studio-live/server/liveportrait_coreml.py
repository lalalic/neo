"""Native Core ML LivePortrait portrait engine. Model revision 313d70b7.
LivePortrait geometry (MIT, Kuaishou), split Core ML model interfaces by
rooster-cam/liveportrait-coreml. Grid sampling is performed on CPU.
"""
import os,time,math
from pathlib import Path
import cv2
import numpy as np
import torch
import torch.nn.functional as TF
import coremltools as ct
torch.set_num_threads(min(6,os.cpu_count() or 4))
torch.set_num_interop_threads(1)
cv2.setNumThreads(1)
D=Path(os.environ['NEO_LIVEPORTRAIT_RUNTIME'])
def arr(x):return np.ascontiguousarray(x,dtype=np.float16)
def tensor(x):return torch.from_numpy(np.array(x,dtype=np.float32,copy=True))
def rotation(p):
    def deg(x):return (torch.softmax(tensor(x),1)*torch.arange(66)).sum().item()*3-97.5
    x,y,z=[math.radians(deg(p[k])) for k in ('pitch','yaw','roll')]
    cx,sx,cy,sy,cz,sz=math.cos(x),math.sin(x),math.cos(y),math.sin(y),math.cos(z),math.sin(z)
    rx=torch.tensor([[1,0,0],[0,cx,-sx],[0,sx,cx]])
    ry=torch.tensor([[cy,0,sy],[0,1,0],[-sy,0,cy]])
    rz=torch.tensor([[cz,-sz,0],[sz,cz,0],[0,0,1]])
    return (rz@ry@rx).T
def motion(p):
    return dict(kp=tensor(p['kp']).reshape(1,21,3),exp=tensor(p['exp']).reshape(1,21,3),R=rotation(p),scale=tensor(p['scale']).reshape(1,1,1),t=tensor(p['t']).reshape(1,1,3))
def transformed(p):
    t=p['t'].clone();t[...,2]=0
    return p['scale']*(p['kp']@p['R']+p['exp'])+t
def crop_face(im,bbox,source=False):
    h,w=im.shape[:2];x1,y1,x2,y2=map(float,bbox)
    # The source keeps its whole image when the portrait is already framed.
    if source and .8<w/h<1.25 and .34<(x2-x1)/w<.71 and .25<(x1+x2)/(2*w)<.75:
        return cv2.resize(im,(256,256))
    size=max(x2-x1,(y2-y1)*.85)*2.05
    if not math.isfinite(size) or size<16:raise ValueError('invalid face geometry')
    cx=(x1+x2)/2;cy=(y1+y2)/2-(y2-y1)*.12
    mat=np.float32([[256/size,0,128-cx*256/size],[0,256/size,128-cy*256/size]])
    return cv2.warpAffine(im,mat,(256,256),borderMode=cv2.BORDER_REPLICATE)
def image_input(im):
    return arr(cv2.cvtColor(im,cv2.COLOR_BGR2RGB).transpose(2,0,1)[None]/255.)
class Engine:
    def __init__(self):
        self.models={n:ct.models.CompiledMLModel(str(D/(n+'.mlmodelc')),compute_units=ct.ComputeUnit.CPU_AND_NE) for n in ('F','M','S','Wcore','Wtail','G')}
        z,y,x=torch.meshgrid(torch.linspace(-1,1,16),torch.linspace(-1,1,64),torch.linspace(-1,1,64),indexing='ij')
        self.grid=torch.stack((x,y,z),-1).reshape(1,1,16,64,64,3)
    def predict(self,n,**kw):return self.models[n].predict({k:arr(v) for k,v in kw.items()})
    def source(self,im):
        inp=image_input(im);feat=self.predict('F',image=inp)
        self.f=tensor(feat['f_s']);self.comp=tensor(feat['compressed'])
        self.s=motion(self.predict('M',image=inp));self.ks=transformed(self.s)
        self.gs=torch.exp(-.5*((self.grid-self.ks.reshape(1,21,1,1,1,3))**2).sum(-1)/.01)
    def render(self,driving):
        d=motion(self.predict('M',image=image_input(driving)))
        t=d['t'].clone();t[...,2]=0
        kd=self.s['scale']*(self.s['kp']@d['R']+d['exp'])+t
        delta=tensor(self.predict('S',kp_pair=torch.cat((self.ks.reshape(1,-1),kd.reshape(1,-1)),1).numpy())['delta'])
        kd=kd+delta[:,:63].reshape(1,21,3);kd[...,:2]+=delta[:,63:].reshape(1,1,2)
        sparse=torch.cat([self.grid,self.grid+(self.ks-kd).reshape(1,21,1,1,1,3)],dim=1)
        deform=TF.grid_sample(self.comp.expand(22,-1,-1,-1,-1).contiguous(),sparse.reshape(22,16,64,64,3),align_corners=False).reshape(1,22,4,16,64,64)
        gd=torch.exp(-.5*((self.grid-kd.reshape(1,21,1,1,1,3))**2).sum(-1)/.01)
        heat=torch.cat([torch.zeros_like(gd[:,:1]),gd-self.gs],1).unsqueeze(2)
        hg=torch.cat((heat,deform),2).reshape(1,110,16,64,64)
        w=self.predict('Wcore',hg_in=hg.numpy())
        mask=tensor(w['mask']);deformation=(sparse*mask.unsqueeze(-1)).sum(1)
        warped=TF.grid_sample(self.f,deformation,align_corners=False).reshape(1,512,64,64)
        feat=self.predict('Wtail',warped=warped.numpy())['feature']*w['occlusion']
        image=self.predict('G',feature=feat)['image']
        if not np.isfinite(image).all():raise ValueError('non-finite generated image')
        image=np.clip(image[0].transpose(1,2,0).astype(np.float32)*255,0,255).astype(np.uint8)
        return cv2.cvtColor(image,cv2.COLOR_RGB2BGR)
