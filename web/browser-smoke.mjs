// SPDX-License-Identifier: GPL-3.0-or-later
// Optional local browser qualification. Use only an already-admitted Playwright module.
import { startPreview } from "./preview-server.mjs";
import { createRequire } from "node:module";
import { resolve } from "node:path";
import assert from "node:assert/strict";
const modulePath=process.env.GC_FILES_PLAYWRIGHT_MODULE, evidence=process.env.GC_FILES_BROWSER_EVIDENCE;
assert.ok(modulePath&&evidence,"Provide admitted Playwright module path and private evidence directory");
const require=createRequire(import.meta.url);
const {chromium}=require(modulePath);
const preview=await startPreview();
const url=preview.url;
let browser;
try{
  browser=await chromium.launch({headless:true});
  const page=await browser.newPage({viewport:{width:1366,height:900},colorScheme:"light"});
  const errors=[],foreign=[],consoleErrors=[];
  page.on("pageerror",e=>errors.push(e.message));
  page.on("console",m=>{if(m.type()==="error")consoleErrors.push(m.text());});
  page.on("request",r=>{if(!r.url().startsWith(new URL(url).origin+"/"))foreign.push(r.url());});
  await page.goto(url);
  const ready=()=>page.locator("#listing[aria-busy=false]").waitFor();
  await ready();
  const check=async(label,fn)=>{await fn();console.log("PASS",label);};
  await check("desktop layout and non-card workspace",async()=>{
    assert.equal(await page.locator("#entries li").count(),9);
    assert.equal(await page.locator(".gc-card").count(),0);
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    assert.ok(await page.locator("img.product-symbol").evaluate(e=>e.complete&&e.naturalWidth===128));
    assert.equal(await page.locator('link[rel="icon"]').getAttribute("href"),"identity/app-icon.svg");
    assert.equal((await page.request.get(new URL("identity/app-icon.svg",url).href)).status(),200);
    await page.screenshot({path:resolve(evidence,"desktop-light.png"),fullPage:true});
  });
  await check("directory navigation, parent, history and keyboard",async()=>{
    await page.locator("#entries").getByRole("button",{name:"Documents",exact:true}).focus();
    await page.keyboard.press("Enter");await ready();
    assert.equal(await page.locator("#heading").innerText(),"Documents");
    await page.locator("#up").click();await ready();
    assert.equal(await page.locator("#heading").innerText(),"Home");
    await page.locator("#back").click();await ready();
    assert.equal(await page.locator("#heading").innerText(),"Documents");
    await page.locator("#forward").click();await ready();
    assert.equal(await page.locator("#heading").innerText(),"Home");
  });
  await check("search, literal filename display and metadata inspector",async()=>{
    await page.locator("#query").fill("sample");await page.locator("#query").press("Enter");await ready();
    assert.equal(await page.locator("#entries li").count(),1);
    assert.ok((await page.locator("#entries").innerText()).includes("A <sample> & notes.txt"));
    assert.equal(await page.locator("#entries sample").count(),0);
    await page.locator(".file-name").click();await page.locator("#detail-body dl").waitFor();
    assert.ok((await page.locator("#detail-body").innerText()).includes("765 bytes"));
    await page.keyboard.press("Escape");
    assert.equal(await page.locator("#inspector").isVisible(),false);
    assert.equal(await page.locator(".file-name").evaluate(n=>n===document.activeElement),true);
    await page.locator("#clear").click();await ready();
    await page.locator("#entries").getByRole("button",{name:"Details for Family budget.xlsx"}).click();
    await page.locator("#detail-body dl").waitFor();
    await page.screenshot({path:resolve(evidence,"desktop-inspector.png"),fullPage:true});
    await page.locator("#close-details").click();
  });
  await check("visible multi-selection, sorting, keyboard and reset",async()=>{
    const checks=page.locator("#entries input[type=checkbox]");
    await page.getByRole("checkbox",{name:"Select Family budget.xlsx",exact:true}).check();
    await page.getByRole("checkbox",{name:"Select Welcome.txt",exact:true}).check();
    assert.ok((await page.locator("#selection-summary").innerText()).includes("2 selected"));
    await page.locator("#sort").selectOption("size");
    assert.equal(await page.locator("#entries input:checked").count(),2);
    await page.getByRole("checkbox",{name:"Select Documents",exact:true}).focus();
    await page.keyboard.press("Control+a");
    assert.equal(await page.locator("#entries input:checked").count(),9);
    assert.ok((await page.locator("#selection-summary").innerText()).includes("5 unknown sizes"));
    await page.screenshot({path:resolve(evidence,"desktop-selection.png"),fullPage:true});
    await page.keyboard.press("Escape");
    assert.equal(await page.locator("#entries input:checked").count(),0);
    await page.locator("#select-all").click();
    assert.equal(await page.locator("#entries input:checked").count(),9);
    await page.locator("#clear-selection").click();
    assert.equal(await page.locator("#entries input:checked").count(),0);
    await checks.first().check();
    await page.locator("#places").getByRole("button",{name:"Documents",exact:true}).click();await ready();
    assert.equal(await page.locator("#entries input:checked").count(),0);
    await page.locator("#places").getByRole("button",{name:"Home",exact:true}).click();await ready();
    await page.locator("#sort").selectOption("name");
  });
  await check("distinct inspection and selection, list/grid switch",async()=>{
    const row=page.locator("#entries li").filter({hasText:"Welcome.txt"});
    const checkbox=row.getByRole("checkbox");
    await checkbox.check();
    await row.getByRole("button",{name:"Details for Welcome.txt",exact:true}).click();
    await page.locator("#detail-body dl").waitFor();
    assert.equal(await row.evaluate(e=>e.classList.contains("checked")&&e.classList.contains("inspected")),true);
    await checkbox.uncheck();
    assert.equal(await row.evaluate(e=>!e.classList.contains("checked")&&e.classList.contains("inspected")),true);
    assert.equal(await page.locator("#selection-summary").isVisible(),false);
    assert.equal(await row.locator(".inspect-trigger").getAttribute("aria-expanded"),"true");
    await page.getByRole("button",{name:"Grid view",exact:true}).click();
    assert.equal(await page.locator("#listing").getAttribute("data-view"),"grid");
    assert.equal(await page.locator("#columns").isVisible(),false);
    assert.equal(await page.locator("#inspector").isVisible(),true);
    await checkbox.check();
    await page.screenshot({path:resolve(evidence,"desktop-grid-inspector.png"),fullPage:true});
    await page.getByRole("button",{name:"List view",exact:true}).click();
    assert.equal(await checkbox.isChecked(),true);
    await page.locator("#close-details").click();
    assert.equal(await checkbox.isChecked(),true);
    assert.equal(await row.locator(".inspect-trigger").getAttribute("aria-expanded"),"false");
    await page.locator("#clear-selection").click();
  });
  await check("partial, denied, unavailable and empty results",async()=>{
    await page.locator(".scenarios summary").click();
    for(const state of ["partial","denied","unavailable"]){
      if(await page.locator("#select-all").isEnabled())await page.locator("#select-all").click();
      await page.locator("#scenario").selectOption(state);await ready();
      assert.equal(await page.locator("#entries input:checked").count(),0);
      if(state==="partial"){assert.equal(await page.locator("#entries li").count(),2);assert.ok((await page.locator("#status").innerText()).includes("Incomplete"));}
      else{assert.equal(await page.locator("#entries li").count(),0);assert.equal(await page.locator("#empty").isVisible(),true);}
    }
    await page.locator("#scenario").selectOption("normal");await ready();
    await page.locator("#places").getByRole("button",{name:"Empty",exact:true}).click();await ready();
    assert.equal(await page.locator("#empty-title").innerText(),"Empty folder");
    await page.locator("#places").getByRole("button",{name:"Home",exact:true}).click();await ready();
    await page.locator(".scenarios summary").click();
  });
  await check("mobile dark theme, responsive geometry and sorting",async()=>{
    await page.setViewportSize({width:390,height:844});
    await page.locator("#appearance").selectOption("dark");
    assert.equal(await page.locator("html").getAttribute("data-gc-theme"),"dark");
    await page.locator("#sort").selectOption("size");
    assert.ok((await page.locator("#entries li").first().innerText()).includes("Family budget.xlsx"));
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await page.screenshot({path:resolve(evidence,"mobile-dark.png"),fullPage:true});
    await page.locator("#entries input[type=checkbox]").first().check();
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await page.locator("#clear-selection").click();
    await page.getByRole("button",{name:"Grid view",exact:true}).click();
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await page.screenshot({path:resolve(evidence,"mobile-grid.png"),fullPage:true});
    await page.setViewportSize({width:320,height:720});
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await page.locator("#places").getByRole("button",{name:"Empty",exact:true}).focus();
    await page.keyboard.press("Enter");await ready();
    assert.equal(await page.locator("#empty-title").innerText(),"Empty folder");
    await page.locator("#places").getByRole("button",{name:"Home",exact:true}).focus();
    await page.keyboard.press("Enter");await ready();
    await page.emulateMedia({forcedColors:"active",reducedMotion:"reduce"});
    assert.ok(await page.evaluate(()=>matchMedia("(forced-colors: active)").matches));
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await page.screenshot({path:resolve(evidence,"mobile-forced-colors.png"),fullPage:true});
    await page.emulateMedia({forcedColors:"none",reducedMotion:"no-preference"});
  });
  assert.deepEqual(errors,[]);assert.deepEqual(foreign,[]);assert.deepEqual(consoleErrors,[]);
  console.log("PASS no page errors or external requests");
}finally{await browser?.close();await preview.close();}
