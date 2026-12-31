"""Owner-local CoreML portrait animation; same bounded JPEG protocol as FaceFusion."""
import os,sys,base64,json,time
from pathlib import Path
# Load the native runtime's NumPy, OpenCV, Torch and CoreML first.
from liveportrait_coreml import Engine,crop_face,cv2
# Reuse validated local FaceFusion preprocessing and content checks without
# installing duplicate model weights or changing the existing environment.
base=Path(os.environ['NEO_FACEFUSION_RUNTIME'])
site=base/'.venv/lib'/f'python{sys.version_info.major}.{sys.version_info.minor}'/'site-packages'
sys.path.append(str(site))
from facefusion_worker import setup,decode,emit,content_analyser
from facefusion import face_detector,state_manager
from facefusion.face_helper import apply_nms,get_nms_threshold
def single_box(image):
    boxes,scores,_=face_detector.detect_faces(image)
    if not len(boxes):return None
    threshold=get_nms_threshold(state_manager.get_item('face_detector_model'),state_manager.get_item('face_detector_angles'))
    keep=apply_nms(boxes,scores,state_manager.get_item('face_detector_score'),threshold)
    return boxes[keep[0]] if len(keep)==1 else None
MODEL='liveportrait-coreml-fp16'
def run():
    setup()
    engine=None;last_check=0
    for line in sys.stdin:
        try:
            msg=json.loads(line);image=decode(msg.get('jpeg'));now=time.monotonic()
            if msg.get('op')=='source' and engine is None:
                if content_analyser.analyse_frame(image):raise ValueError('source rejected')
                box=single_box(image)
                if box is None:raise ValueError('source requires exactly one face')
                engine=Engine();engine.source(crop_face(image,box,source=True))
                emit({'ok':True,'model':MODEL,'providers':['CoreML CPU_AND_NE','CPU grid sampling']})
            elif msg.get('op')=='frame' and engine is not None:
                if now-last_check>=1:
                    last_check=now
                    if content_analyser.analyse_frame(image):
                        emit({'ok':False,'error':'content rejected'});return
                box=single_box(image)
                if box is None:emit({'ok':True,'found':False});continue
                out=engine.render(crop_face(image,box))
                ok,jpg=cv2.imencode('.jpg',out,[cv2.IMWRITE_JPEG_QUALITY,80])
                if not ok:raise ValueError('encode failed')
                emit({'ok':True,'found':True,'jpeg':base64.b64encode(jpg).decode('ascii'),'ms':round((time.monotonic()-now)*1000)})
            else:raise ValueError('invalid operation')
        except ValueError as exc:
            emit({'ok':False,'error':str(exc)});return
        except Exception:
            emit({'ok':False,'error':'CoreML portrait inference failed'});return
if __name__=='__main__':run()
