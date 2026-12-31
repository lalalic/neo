"""Owner-local FaceFusion 3.5.4 adapter. JSON-lines on stdio; no media files."""
import base64
import io
import json
import os
import sys
import time
from pathlib import Path

import cv2
import numpy as np
import onnxruntime
from PIL import Image
from facefusion import content_analyser, face_classifier, face_detector, face_landmarker, face_recognizer, face_masker, hash_helper, logger, state_manager
from facefusion.face_analyser import get_many_faces
from facefusion.face_store import clear_static_faces
import inspect

MODEL = 'hyperswap_1a_256'
PROVIDERS = ['coreml', 'cpu'] if 'CoreMLExecutionProvider' in onnxruntime.get_available_providers() else ['cpu']
def setup():
    options = {
        'face_detector_model':'yolo_face','face_detector_size':'640x640',
        'face_detector_margin':(0,0,0,0),'face_detector_angles':[0],'face_detector_score':0.5,
        'face_landmarker_model':'2dfan4','face_landmarker_score':0.5,
        'face_mask_types':['box'],'face_mask_blur':0.3,'face_mask_padding':(0,0,0,0),
        'face_occluder_model':'xseg_1','face_parser_model':'bisenet_resnet_34',
        'face_swapper_model':MODEL,'face_swapper_pixel_boost':'256x256','face_swapper_weight':0.5,
        'execution_providers':PROVIDERS,'execution_device_ids':[0],'execution_thread_count':1,
        'video_memory_strategy':'tolerant','download_providers':['github','huggingface'],'download_scope':'full',
        'log_level':'error'
    }
    for key,value in options.items(): state_manager.init_item(key,value)
    logger.init('error')
    # Keep upstream's content-analysis integrity check.
    if hash_helper.create_hash(inspect.getsource(content_analyser).encode()) != 'b14e7b92':
        raise RuntimeError('Upstream content analyser checksum mismatch')

def prepare():
    from facefusion.processors.modules.face_swapper import core as swapper
    # Official prechecks fetch and verify the model hashes. Voice extraction
    # isn't used by this silent, image-only adapter.
    modules=(content_analyser,face_classifier,face_detector,face_landmarker,face_recognizer,swapper)
    if not all(m.pre_check() for m in modules): raise RuntimeError('FaceFusion model checks failed')
    print(json.dumps({'model':MODEL,'providers':PROVIDERS}),flush=True)

def decode(value):
    if not isinstance(value,str) or len(value)>400000: raise ValueError('invalid image')
    data=base64.b64decode(value,validate=True)
    with Image.open(io.BytesIO(data)) as im:
        if im.format!='JPEG' or max(im.size)>640 or min(im.size)<64: raise ValueError('invalid image dimensions')
    result=cv2.imdecode(np.frombuffer(data,np.uint8),cv2.IMREAD_COLOR)
    if result is None: raise ValueError('decode failed')
    return result

def single(frame):
    try:
        faces=get_many_faces([frame])
        return faces[0] if len(faces)==1 else None
    finally:
        clear_static_faces()

def emit(value):
    print(json.dumps(value,separators=(',',':')),flush=True)

def run():
    from facefusion.processors.modules.face_swapper import core as swapper
    source=None
    last_check=0
    for line in sys.stdin:
        try:
            msg=json.loads(line)
            image=decode(msg.get('jpeg'))
            now=time.monotonic()
            if msg.get('op')=='source':
                if content_analyser.analyse_frame(image): raise ValueError('source rejected')
                source=single(image)
                if source is None: raise ValueError('source requires exactly one face')
                emit({'ok':True,'model':MODEL,'providers':PROVIDERS})
            elif msg.get('op')=='frame' and source is not None:
                # Match upstream webcam's periodic content analysis, including first frame.
                if now-last_check>=1:
                    last_check=now
                    if content_analyser.analyse_frame(image):
                        emit({'ok':False,'error':'content rejected'});return
                target=single(image)
                if target is None: emit({'ok':True,'found':False});continue
                out=swapper.swap_face(source,target,image)
                ok,jpg=cv2.imencode('.jpg',out,[cv2.IMWRITE_JPEG_QUALITY,80])
                if not ok: raise ValueError('encode failed')
                emit({'ok':True,'found':True,'jpeg':base64.b64encode(jpg).decode('ascii'),'ms':round((time.monotonic()-now)*1000)})
            else: raise ValueError('invalid operation')
        except ValueError as exc:
            emit({'ok':False,'error':str(exc)})
        except Exception:
            emit({'ok':False,'error':'FaceFusion inference failed'})
            return
if __name__=='__main__':
    setup()
    if '--prepare' in sys.argv: prepare()
    else: run()
