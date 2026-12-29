"""Only synthetic identities and motion, no camera or external inference."""
import os,numpy as np,time,resource,json,hashlib
from pathlib import Path
from gnm.shape import gnm_numpy

def benchmark(path,variant):
    t=time.perf_counter()
    g=gnm_numpy.GNM.from_custom_file(path)
    load=time.perf_counter()-t
    names=list(g.joint_names)
    identity=np.zeros(g.identity_dim,np.float32)
    alternate=identity.copy()
    if variant=='body':
        alternate[list(g.identity_names).index('skel_right_arm')]=0.10
        alternate[list(g.identity_names).index('body_000')]=0.6
    else: alternate[0]=.6
    neutral=g(identity=identity)
    source_neutral=g(identity=alternate)
    times=[]
    sequence=[]
    excursion=[]
    # One deterministic motion track, replayed on two different identities.
    for k in range(65):
        expr=np.zeros(g.expression_dim,np.float32); expr[0]=np.sin(k/12.)
        pose=np.zeros((g.num_joints,3),np.float32)
        pose[names.index('head'),1]=np.sin(k/12.)*.2
        if variant=='body':
            pose[names.index('right_arm'),2]=np.sin(k/12.)*.4
            pose[names.index('right_elbow'),2]=np.sin(k/12.)*.7
            pose[names.index('right_hand_index_2'),2]=np.sin(k/12.)*.4
        t=time.perf_counter()
        a=g(identity=identity,expression=expr,rotations=pose)
        elapsed=(time.perf_counter()-t)*1000
        b=g(identity=alternate,expression=expr,rotations=pose)
        assert a.shape==b.shape==neutral.shape and np.isfinite(a).all() and np.isfinite(b).all()
        assert np.allclose(a,g(identity=identity,expression=expr,rotations=pose),rtol=1e-5,atol=1e-7)
        if k>=5: times.append(elapsed)
        excursion.append(float(np.max(np.linalg.norm(a-neutral,axis=-1))))
        if k==16:
            distinct=float(np.max(np.linalg.norm(a-b,axis=-1)))
            assert distinct>1e-5
    assert max(excursion)>0.01
    return dict(variant=variant,model_sha256=hashlib.file_digest(open(path,'rb'),'sha256').hexdigest(),vertices=len(neutral),triangles=len(g.triangles),identity_dim=g.identity_dim,expression_dim=g.expression_dim,joints=g.num_joints,load_seconds=load,frames=len(times),median_ms=float(np.median(times)),p95_ms=float(np.percentile(times,95)),max_motion_m=max(excursion),same_motion_different_identity_max_delta_m=distinct,peak_process_rss_bytes=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss)

if __name__=='__main__':
    import sys
    key=sys.argv[1]
    path=Path(os.environ['GNM_HEAD']) if key=='head' else Path(os.environ['GNM_LAB'])/'gnm_body.npz'
    print(json.dumps(benchmark(path,key),indent=2))
