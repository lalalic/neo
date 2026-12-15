import './fixture.mjs';
import {describe,it,expect} from "vitest";
import {externalizePreviewMedia,resolveMountedFile,resolvePreviewSource,resolvePreviewPath,publishPlayerBundle,publicOrigin,EXPORT_ROOT,versionPreviewMedia} from "../remote-assets.mjs";
import {readFileSync,rmSync,writeFileSync,mkdirSync,mkdtempSync,symlinkSync,realpathSync} from "node:fs";
import {join} from "node:path";
import {hostRuntime} from "../runtime.mjs";
const {fingerprintInputs}=hostRuntime().fingerprint;
import {tmpdir} from "node:os";
const id="11111111-2222-4333-8444-555555555555";
describe("NeoY backed preview files",()=>{
  it("publishes generated media as persistent files under NeoY export root",()=>{
    const input={root:{children:[
      {type:"audio",src:"data:audio/wav;base64,UklGRg=="},
      {type:"scene",children:[{type:"component",jsx:"<img src='data:image/svg+xml,%3Csvg%3E%3C%2Fsvg%3E' />"}]}
    ]}};
    try{
      const {compiled,assets}=externalizePreviewMedia(input,id,"https://example.org");
      expect(assets).toEqual(["0.wav","1.svg"]);
      expect(compiled.root.children[0].src).toBe("https://example.org/files/markcut/generated/"+id+"/0.wav");
      expect(compiled.root.children[1].children[0].jsx).toContain("https://example.org/files/markcut/generated/"+id+"/1.svg");
      expect(readFileSync(join(EXPORT_ROOT,"generated",id,"0.wav")).toString("hex")).toBe("52494646");
      expect(JSON.stringify(compiled)).not.toContain("data:");
      expect(input.root.children[0].src).toContain("data:audio/");
    }finally{rmSync(join(EXPORT_ROOT,"generated",id),{recursive:true,force:true});}
  });
  it("snapshots a local GLB for hosted model3d preview without changing the source",()=>{
    const dir=mkdtempSync(join(tmpdir(),"markcut-model3d-"));
    const source=join(dir,"toy.glb");
    const data=Buffer.from("glTF\x02\x00\x00\x00","binary");
    writeFileSync(source,data);
    try {
      const tree={root:{type:"root",children:[{type:"model3d",src:"toy.glb",durationInSeconds:2}]}};
      const {compiled,assets}=externalizePreviewMedia(tree,id,"https://example.org",dir);
      expect(assets).toEqual(["file-0.glb"]);
      expect(compiled.root.children[0].src).toBe("https://example.org/files/markcut/generated/"+id+"/file-0.glb");
      expect(readFileSync(join(EXPORT_ROOT,"generated",id,"file-0.glb"))).toEqual(data);
      expect(readFileSync(source)).toEqual(data);
    } finally {
      rmSync(dir,{recursive:true,force:true});
      rmSync(join(EXPORT_ROOT,"generated",id),{recursive:true,force:true});
    }
  });
  it("freezes alpha masks without proxying or losing bytes and binds revision fingerprints",()=>{
    const dir=mkdtempSync(join(tmpdir(),"markcut-alpha-"));
    const mask=join(dir,"mask.png"),video=join(dir,"video.md");
    const bytes=Buffer.from("89504e470d0a1a0a00010203","hex");
    const source='# video\n\n## Test\n- image src:mask.png duration:1 mask:{"type":"alpha","space":"layer","src":"mask.png"}';
    writeFileSync(mask,bytes);writeFileSync(video,source);
    try{
      const tree={root:{children:[{type:"image",src:"mask.png",mask:{type:"alpha",space:"layer",src:"mask.png"}}]}};
      const first=fingerprintInputs(video);
      const {compiled,assets}=externalizePreviewMedia(tree,id,"https://example.org",dir);
      const uri=compiled.root.children[0].mask.src;
      expect(uri).toMatch(/\/files\/markcut\/generated\//);
      expect(uri).not.toEqual(compiled.root.children[0].src);
      expect(readFileSync(join(EXPORT_ROOT,"generated",id,uri.split("/").at(-1)))).toEqual(bytes);
      expect(versionPreviewMedia(compiled,"https://example.org",{},EXPORT_ROOT).root.children[0].mask.src).toBe(uri);
      writeFileSync(mask,Buffer.concat([bytes,Buffer.from([9])]));
      expect(fingerprintInputs(video).assets).not.toEqual(first.assets);
      expect(first.assets.filter(a=>a[0]==="mask.png")).toHaveLength(2);
    }finally{rmSync(dir,{recursive:true,force:true});rmSync(join(EXPORT_ROOT,"generated",id),{recursive:true,force:true});}
  });
  it("rejects a local HTTP media reference",()=>{
    expect(()=>externalizePreviewMedia({src:"http://127.0.0.1:4571/asset"},id,"https://example.org")).toThrow(/HTTPS|local media URL/);
  });
  it("resolves files below NeoY mounts",()=>{
    expect(resolveMountedFile("/tmp/vlog/README.md","https://example.org",{vlog:"/tmp/vlog"})).toBe("https://example.org/files/vlog/README.md");
  });
  it("maps video and image references relative to mounted markdown",()=>{
    const url=resolvePreviewSource("./assets/shot.mp4","/tmp/vlog/runs/20260909","https://example.org",{vlog:"/tmp/vlog"});
    expect(url).toBe("https://example.org/files/vlog/runs/20260909/assets/shot.mp4");
    expect(()=>resolvePreviewSource("../secret.mp4","/tmp/vlog","https://example.org",{vlog:"/tmp/vlog"})).toThrow(/mounted root/);
  });
  it("resolves only allowlisted NeoY Markdown URLs to absolute files",()=>{
    const base=mkdtempSync(join(tmpdir(),"markcut-mount-"));
    const file=join(base,"video.md");
    const outside=join(base,"..","secret.md");
    writeFileSync(file,"# video");
    symlinkSync("/etc/hosts",join(base,"escape.md"));
    try{
      const roots={vlog:base};
      expect(resolvePreviewPath("https://example.org/files/vlog/video.md","https://example.org",roots)).toBe(realpathSync(file));
      expect(resolvePreviewPath("/files/vlog/video.md","https://example.org",roots)).toBe(realpathSync(file));
      expect(()=>resolvePreviewPath("https://other.org/files/vlog/video.md","https://example.org",roots)).toThrow(/Only host/);
      expect(()=>resolvePreviewPath("/files/vlog/escape.md","https://example.org",roots)).toThrow(/escapes/);
      expect(()=>resolvePreviewPath("/files/markcut/generated/a.md","https://example.org",roots)).toThrow(/Invalid/);
    }finally{rmSync(base,{recursive:true,force:true});}
  });
  it("publishes hashed player script under NeoY exports",()=>{
    const script=join(EXPORT_ROOT,"test-fixture.js");
    mkdirSync(EXPORT_ROOT,{recursive:true});
    writeFileSync(script,"console.log('test')");
    try{
      const url=publishPlayerBundle(script,"https://example.org");
      expect(url).toMatch(/^https:\/\/example.org\/files\/markcut\/player\/[a-f0-9]{20}\.js$/);
      expect(readFileSync(join(EXPORT_ROOT,"player",url.split("/").pop()!)).toString()).toBe("console.log('test')");
    }finally{rmSync(script,{force:true});}
  });
});
