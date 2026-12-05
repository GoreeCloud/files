// SPDX-License-Identifier: GPL-3.0-or-later
import {test} from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {createHash} from "node:crypto";
import {sampleResponse,requestFor,root,places,parentPath,breadcrumbPaths,fileLabel} from "./sample.mjs";
import {pathHex} from "../sdk/discovery.mjs";
const p=s=>pathHex(new TextEncoder().encode(s));
test("pinned Stable UI files remain byte-identical to the recorded snapshot",()=>{
  const manifest=JSON.parse(readFileSync(new URL("vendor/gc-ui/provenance.json",import.meta.url)));
  assert.equal(manifest.commit,"31513cd3fd72c760b4540cd864fd0e0d87446d95");
  for(const [file,sha] of Object.entries(manifest.sha256))
    assert.equal(createHash("sha256").update(readFileSync(new URL("vendor/gc-ui/"+file,import.meta.url))).digest("hex"),sha);
});
test("fixture browsing, exact parent paths and empty folders",()=>{
  const result=sampleResponse(requestFor("list",root));
  assert.equal(result.status,"ok");assert.ok(result.entries.some(f=>fileLabel(f.path_hex)==="Documents"));
  assert.ok(!result.entries.some(f=>fileLabel(f.path_hex).startsWith(".")));
  assert.equal(parentPath(p("Documents/Reference")),p("Documents"));
  assert.deepEqual(breadcrumbPaths(p("Documents/Reference")),[root,p("Documents"),p("Documents/Reference")]);
  assert.equal(sampleResponse(requestFor("list",p("Empty"))).entries.length,0);
  assert.equal(places.length,6);
});
test("search is scoped, ASCII insensitive, and partial states are explicit",()=>{
  const response=sampleResponse(requestFor("search",p("Documents"),"PDF"));
  assert.equal(response.entries.length,2);
  assert.equal(sampleResponse({...requestFor("search",root,"PDF"),depth:0}).incomplete,true);
  assert.ok(response.entries.every(e=>e.display_path.startsWith("Documents/")));
  assert.equal(sampleResponse(requestFor("search",root,"no-match")).entries.length,0);
  const partial=sampleResponse(requestFor("list",root),"partial");
  assert.equal(partial.entries.length,2);assert.equal(partial.incomplete,true);
});
test("fixture denial, unavailable and byte-preserving inspection",()=>{
  const r=requestFor("list",root);
  assert.equal(sampleResponse(r,"denied").code,"denied");
  assert.equal(sampleResponse(r,"unavailable").code,"unavailable");
  assert.equal(sampleResponse({...r,provider:"unknown"}).code,"denied");
  assert.equal(sampleResponse({...r,include_hidden:true}).code,"denied");
  assert.equal(sampleResponse(requestFor("inspect",p(".hidden-example"))).code,"denied");
  const raw=pathHex(new Uint8Array([114,97,119,45,255]));
  assert.equal(sampleResponse(requestFor("inspect",raw)).entry.display_path,"raw-\\xff");
  assert.equal(sampleResponse(requestFor("inspect",p("Family budget.xlsx"))).entry.bytes,"48312");
});

test("preview server is loopback-only, static allowlisted and denies foreign host",async()=>{
  const {startPreview}=await import("./preview-server.mjs");
  const {request}=await import("node:http");
  const preview=await startPreview();
  try {
    assert.equal(preview.server.address().address,"127.0.0.1");
    const page=await fetch(preview.url);
    assert.equal(page.status,200);
    assert.ok(page.headers.get("content-security-policy").includes("connect-src 'none'"));
    assert.ok((await page.text()).includes("Local preview"));
    const origin=new URL(preview.url).origin;
    for(const path of ["/.git/config","/web/vendor/gc-ui/LICENSE","/web/preview-server.mjs","/web/../Cargo.toml","/web/index.html?x=1"]){
      const denied=await fetch(origin+path);assert.equal(denied.status,404);await denied.text();
    }
    const code=await new Promise((resolve,reject)=>{
      const req=request(preview.url,{headers:{Host:"untrusted.invalid"}},res=>{res.resume();resolve(res.statusCode);});
      req.on("error",reject);req.end();
    });
    assert.equal(code,403);
    const denied=await fetch(preview.url,{method:"POST"});assert.equal(denied.status,403);await denied.text();
  } finally {await preview.close();}
});

test("selection aggregates exact visible identifiers and unknown sizes without recursion",async()=>{
  const {selectionSummary}=await import("./sample.mjs");
  const entries=sampleResponse(requestFor("list",root)).entries;
  const selected=new Set([p("Family budget.xlsx"),p("Welcome.txt"),p("Documents"),p("Documents/Reading list.pdf")]);
  assert.deepEqual(selectionSummary(entries,selected),{count:3,files:2,folders:1,unknown:1,bytes:"50360"});
  assert.deepEqual(selectionSummary(entries,new Set()),{count:0,files:0,folders:0,unknown:0,bytes:"0"});
  assert.equal(selectionSummary([{path_hex:"61",kind:"file",bytes:"18446744073709551615"},{path_hex:"62",kind:"file",bytes:"1"}],new Set(["61","62"])).bytes,"18446744073709551616");
});
