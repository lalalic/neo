"""Test official semantic-to-PCA projection on synthetic expression weights."""
import os, time, json, numpy as np
from pathlib import Path
from gnm.shape import gnm_numpy
from gnm.shape.conversion.openxr.openxr_to_pca import openxr_to_pca_converter
d=Path(os.environ['GNM_LAB'])
h=gnm_numpy.GNM.from_custom_file(os.environ['GNM_HEAD'])
x=gnm_numpy.GNM.from_custom_file(d/'gnm_openxr_head.npz')
b=gnm_numpy.GNM.from_custom_file(d/'gnm_body.npz')
t=time.perf_counter()
c=openxr_to_pca_converter.OpenXRToPCAConverter(h,x)
prep=time.perf_counter()-t
w=np.zeros(x.expression_dim,np.float32)
for n in ('jaw_drop','lip_corner_puller_l','eyes_closed_l'):
    w[x.expression_names.index(n)]=.7
p=c(w)
assert p.shape==(383,) and np.isfinite(p).all() and np.linalg.norm(p)>0
a=x(expression=w)-x()
v=h(expression=p)-h()
vbody=b(expression=p)-b()
ms=[]
for i in range(1000):
    start=time.perf_counter()
    c(w)
    ms.append((time.perf_counter()-start)*1000)
print(json.dumps(dict(openxr_dim=x.expression_dim,pca_dim=len(p),prep_seconds=prep,
    median_ms=float(np.median(ms)),p95_ms=float(np.percentile(ms,95)),
    rms_mm=float(np.sqrt(np.mean(np.sum((a-v)**2,axis=-1)))*1000),
    body_max_mm=float(np.max(np.linalg.norm(vbody,axis=-1))*1000)),indent=2))
