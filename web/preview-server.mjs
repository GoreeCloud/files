// SPDX-License-Identifier: GPL-3.0-or-later
// Synthetic local preview only. Fixed asset allowlist; never serves the filesystem.
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
const paths=new Map([
  ["/web/","web/index.html"],["/web/index.html","web/index.html"],
  ...["workspace.css","workspace.mjs","sample.mjs","vendor/gc-ui/tokens.css","vendor/gc-ui/components.css","vendor/gc-ui/theme.js","vendor/gc-ui/gc-icons.svg"].map(p=>["/web/"+p,"web/"+p]),
  ["/web/identity/app-icon.svg","assets/identity/app-icon.svg"],
  ["/sdk/discovery.mjs","sdk/discovery.mjs"]
]);
const types={html:"text/html",css:"text/css",mjs:"text/javascript",js:"text/javascript",svg:"image/svg+xml"};
const headers={"Cache-Control":"no-store","X-Content-Type-Options":"nosniff","Referrer-Policy":"no-referrer",
  "Content-Security-Policy":"default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'none'; base-uri 'none'; form-action 'none'; object-src 'none'; frame-ancestors 'none'"};
export async function startPreview() {
  const server=createServer(async(req,res)=>{
    // Host check excludes DNS-rebinding names; server remains loopback-only.
    const address=server.address();
    if(!address||req.headers.host!=="127.0.0.1:"+address.port||req.method!=="GET"){
      res.writeHead(403,headers);res.end();return;
    }
    if(req.url==="/"){res.writeHead(302,{...headers,Location:"/web/"});res.end();return;}
    const file=paths.get(req.url);
    if(!file){res.writeHead(404,headers);res.end();return;}
    try {
      const body=await readFile(new URL("../"+file,import.meta.url));
      res.writeHead(200,{...headers,"Content-Type":types[file.split(".").at(-1)]+"; charset=utf-8"});
      res.end(body);
    } catch {res.writeHead(500,headers);res.end();}
  });
  server.requestTimeout=5000;server.headersTimeout=5000;server.keepAliveTimeout=1000;
  await new Promise((resolve,reject)=>{
    server.once("error",reject);
    server.listen(0,"127.0.0.1",()=>{server.removeListener("error",reject);resolve();});
  });
  return {url:"http://127.0.0.1:"+server.address().port+"/web/",server,
    close:()=>new Promise((resolve,reject)=>server.close(err=>err?reject(err):resolve()))};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
  if(process.argv.length!==2){console.error("Usage: node web/preview-server.mjs");process.exitCode=2;}
  else{
    const preview=await startPreview();
    console.log("Synthetic Files preview — no real storage or authentication");
    console.log(preview.url);
    console.log("Press Ctrl+C to stop.");
    let stopping=false;
    const stop=async()=>{if(stopping)return;stopping=true;await preview.close();};
    process.once("SIGINT",stop);process.once("SIGTERM",stop);
  }
}
