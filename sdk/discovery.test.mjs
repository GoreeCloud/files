// SPDX-License-Identifier: GPL-3.0-or-later
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { buildRequest, encodeRequest, decodeResponse, displayPath, pathHex, ProtocolError, LIMITS } from "./discovery.mjs";
const enc = new TextEncoder();
const p = s => pathHex(enc.encode(s));
const inspect = {version:1,operation:"inspect",provider:"local-a",grant:"grant-a",path_hex:p("report")};
const list = {...inspect,operation:"list",path_hex:p("."),include_hidden:false,entries:64,scanned:10000,depth:0};
const search = {...list,operation:"search",query:"report",depth:2};
const file = (s, bytes="7") => ({path_hex:p(s),kind:"file",bytes});
const report = (entries, more={}) => ({version:1,status:"ok",entries,scanned:entries.length,skipped_errors:0,truncated:false,incomplete:false,...more});
const receive = (value,req=list) => decodeResponse(enc.encode(JSON.stringify(value)),req);
const bad = (f,code="invalid_response") => assert.throws(f,e=>e instanceof ProtocolError && e.code===code);
test("request constructors are explicit, bounded and immutable",()=>{
  for (const req of [inspect,list,search]) {
    const built=buildRequest(req);
    assert.ok(Object.isFrozen(built));
    assert.deepEqual(JSON.parse(new TextDecoder().decode(encodeRequest(req))),req);
  }
  for (const change of [{version:2},{provider:"a\n"},{grant:""},{path_hex:"2f"},{path_hex:"2E"},{path_hex:"00"},{path_hex:"2e2e"},{path_hex:"612f2f62"},{principal:"x"},{root:"/tmp"},{entries:1}])
    bad(()=>buildRequest({...inspect,...change}),"invalid_request");
  for(const change of [{entries:65},{entries:0},{depth:1},{scanned:10001},{include_hidden:"false"}])
    bad(()=>buildRequest({...list,...change}),"invalid_request");
  for(const query of ["","x".repeat(1025),"a\0","\ud800","😀".repeat(257)])
    bad(()=>buildRequest({...search,query}),"invalid_request");
  assert.equal(buildRequest({...search,query:"😀".repeat(256)}).query.length,512);
});
test("byte-aligned path splitting and lossless identifiers",()=>{
  assert.equal(pathHex(new Uint8Array([0x12,0xf0])),"12f0");
  assert.equal(displayPath("12f0"),"\\x12\\xf0");
  const raw=pathHex(new Uint8Array([0x72,0x61,0x77,0x2d,0xff]));
  assert.equal(displayPath(raw),"raw-\\xff");
  assert.equal(displayPath(p("raw-\\xff")),"raw-\\\\xff");
  assert.equal(displayPath(p("日本語/é")),"日本語/é");
  assert.equal(displayPath(p("a\u202eb\n")),"a\\u{202e}b\\u{a}");
  assert.equal(displayPath(p("\ufeffname")),"\\u{feff}name");
  for(const x of ["","0","2E","2f","2e2e","612f2e","612f","00"]) bad(()=>displayPath(x));
});
test("strict response serialization rejects ambiguous JSON and raw errors",()=>{
  const good=JSON.stringify({version:1,status:"ok",entry:file("report")});
  for (const raw of [good+" ",good.replace('"version":1','"version":1.0'),good.replace('"version":1','"version":1,"version":1'),
    good.replace('"version":1','"version":1,"vers\\u0069on":1'),good.replace('"kind":"file"','"kind":"file","kind":"file"'),"null","[]","{}",
    '{"version":1,"status":"error","code":"denied","detail":"private"}',
    '{"version":1,"status":"error","code":"PRIVATE backend"}'])
    bad(()=>decodeResponse(enc.encode(raw),inspect));
  bad(()=>decodeResponse(new Uint8Array([0xff]),inspect));
  bad(()=>decodeResponse(new Uint8Array(LIMITS.responseBytes+1),inspect));
  for(const code of ["invalid_request","request_too_large","unsupported_version","denied","unavailable"])
    assert.deepEqual(receive({version:1,status:"error",code},inspect),{version:1,status:"error",code});
});
test("entry metadata and exact u64 sizes",()=>{
  const value={version:1,status:"ok",entry:file("report","18446744073709551615")};
  const result=receive(value,inspect);
  assert.equal(result.entry.bytes,"18446744073709551615");
  assert.equal(result.entry.display_path,"report");
  assert.ok(Object.isFrozen(result.entry));
  for(const bytes of [null,7,"01","-1","18446744073709551616","1\n","1.5"])
    bad(()=>receive({...value,entry:{...value.entry,bytes}},inspect));
  bad(()=>receive({...value,entry:file("other")},inspect));
  bad(()=>receive({...value,entry:{...value.entry,kind:"directory"}},inspect));
});
test("list/search results remain inside the originating scope",()=>{
  const req={...list,path_hex:p("folder")};
  assert.equal(receive(report([file("folder/report")]),req).entries[0].display_path,"folder/report");
  for(const name of ["folder","folderx/report","other/report","folder/sub/report","folder/.hidden"])
    bad(()=>receive(report([file(name)]),req));
  const query={...search,path_hex:p("folder"),depth:1};
  assert.equal(receive(report([file("folder/sub/REPORT")]),query).entries.length,1);
  for(const name of ["folder/sub/x/REPORT","folder/.hidden/REPORT","folder/other","other/REPORT"])
    bad(()=>receive(report([file(name)]),query));
  assert.equal(receive(report([file(".base/REPORT")]),{...query,path_hex:p(".base")}).entries.length,1);
  bad(()=>receive(report([file("report"),file("report")])));
});
test("partial results, counts and operation shape validated",()=>{
  const value=receive(report([file("report")],{scanned:2,truncated:true,incomplete:true}),{...list,entries:1});
  assert.equal(value.incomplete,true);
  assert.ok(Object.isFrozen(value.entries));
  assert.equal(receive(report([],{scanned:0,skipped_errors:1,incomplete:true})).incomplete,true);
  for(const change of [{scanned:0},{scanned:10001},{skipped_errors:1},{incomplete:true},{truncated:true},{skipped_errors:-1},{entries:[file("a"),file("b")]}])
    bad(()=>receive(report([file("report")],change),{...list,entries:1}));
  bad(()=>receive(report([file("report")]),inspect));
});
test("real Rust gateway interoperability fixture",()=>{
  const fixture=process.env.GC_FILES_CONTRACT_FIXTURE;
  assert.ok(fixture,"GC_FILES_CONTRACT_FIXTURE is required");
  const cases=JSON.parse(readFileSync(fixture,"utf8"));
  assert.equal(cases.length,6);
  for(const c of cases) {
    const result=decodeResponse(enc.encode(c.response),c.request);
    assert.equal(result.status,c.status,c.name);
    if(c.status==="error") assert.equal(result.code,"denied");
    else if(c.request.operation==="inspect") assert.equal(result.entry.bytes,c.bytes);
    else assert.equal(result.incomplete,c.incomplete);
  }
  assert.equal(decodeResponse(enc.encode(cases[1].response),cases[1].request).entry.display_path,"raw-\\xff");
});
