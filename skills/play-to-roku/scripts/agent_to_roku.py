#!/usr/bin/env python3
"""Verified Agent-to-Neo-Roku playback using Roku ECP deep links.

Examples:
  python3 tests/agent_to_roku.py --show xKLAIe7Zrp6 --episode fcQyIHpDEL0 --title '沙丘：预言 - 01'
  python3 tests/agent_to_roku.py --show zYUFCNeQGhK --episode zYUFCNeQGhK --title '沙丘' --media-type movie

Only iyf.tv identifiers can be passed to Roku; never accepts arbitrary URLs.
"""
import argparse
import os
import json
import re
import time
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET

ROKU='http://' + os.environ.get('NEO_ROKU_TV_IP', '10.0.0.35') + ':8060'
ID=re.compile(r'^[A-Za-z0-9_-]{6,64}$')

def get(path):
    with urllib.request.urlopen(ROKU+path,timeout=5) as response:
        return ET.fromstring(response.read())

def send(path):
    with urllib.request.urlopen(urllib.request.Request(ROKU+path,data=b'',method='POST'),timeout=6) as response:
        return response.status

def power_state():
    return get('/query/device-info').findtext('power-mode')

def active_app():
    return get('/query/active-app').find('app')

def build_deep_link(show, episode):
    if not ID.fullmatch(show) or not ID.fullmatch(episode):
        raise ValueError('Invalid IYF show or episode id')
    return f'iyf:{show}:{episode}'

def current_player():
    player=get('/query/media-player')
    pos=player.find('position')
    return {
        'state':player.get('state'),
        'error':player.get('error'),
        'position_ms':int(pos.text.split()[0]) if pos is not None and pos.text else None
    }

def wait_device_on():
    for _ in range(15):
        if power_state()=='PowerOn':
            return
        time.sleep(1)
    raise RuntimeError('Roku did not wake to PowerOn')

def play(show, episode, title, media_type='episode', verify=True):
    content_id=build_deep_link(show,episode)
    if media_type not in ('movie','episode','series'):
        raise ValueError('Unsupported Roku mediaType')
    mode=power_state()
    if mode!='PowerOn':
        if mode not in ('DisplayOff','PowerOff'):
            raise RuntimeError('Unexpected Roku power state '+str(mode))
        # This MAGNAVOX TV responds to Power toggle from DisplayOff.
        wake=send('/keypress/Power')
        wait_device_on()
    app=active_app()
    already_running=app is not None and app.get('id')=='dev'
    path='/input' if already_running else '/launch/dev'
    params={'contentId':content_id,'mediaType':media_type,'title':title[:110]}
    result=send(path+'?'+urllib.parse.urlencode(params))
    if result not in (200,202,204):
        raise RuntimeError('Deep-link ECP request failed: '+str(result))
    if not verify:
        return {'ok':True,'accepted':True,'verified_playing':False,'ecp_method':path}
    observed=[]
    for _ in range(42):
        try:
            app=active_app()
            if app is not None and app.get('id')=='dev':
                player=current_player()
                observed.append(player)
                if player['state']=='play' and player['error'] in (None,'false'):
                    at=player['position_ms']
                    if at is not None:
                        time.sleep(1)
                        later=current_player()
                        if later['state']=='play' and (later['position_ms'] or 0)>at:
                            return {'ok':True,'accepted':True,'verified_playing':True,
                                    'title':title,'media_type':media_type,'ecp_method':path,
                                    'start_position_ms':at,'later_position_ms':later['position_ms']}
                if player['state']=='error':
                    raise RuntimeError('Roku player reported error')
        except urllib.error.URLError:
            pass
        time.sleep(.5)
    return {'ok':False,'accepted':True,'verified_playing':False,'ecp_method':path,
            'reason':'Roku did not confirm advancing playback', 'recent_states':observed[-6:]}

def main():
    p=argparse.ArgumentParser()
    p.add_argument('--show',required=True)
    p.add_argument('--episode',required=True)
    p.add_argument('--title',default='Agent 播放')
    p.add_argument('--media-type',choices=['movie','episode','series'],default='episode')
    p.add_argument('--dry-run',action='store_true')
    p.add_argument('--no-verify',action='store_true')
    args=p.parse_args()
    content_id=build_deep_link(args.show,args.episode)
    if args.dry_run:
        print(json.dumps({'ok':True,'contentId':content_id,'mediaType':args.media_type,'dry_run':True},ensure_ascii=False))
        return
    result=play(args.show,args.episode,args.title,args.media_type,verify=not args.no_verify)
    print(json.dumps(result,ensure_ascii=False))
    if not result['ok']:raise SystemExit(3)

if __name__=='__main__':
    main()
