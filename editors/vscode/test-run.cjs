const assert = require("node:assert/strict");
const vm = require("node:vm");
const fs = require("node:fs");
const path = require("node:path");
const vscode = { Uri: class {}, window: { activeTextEditor: {document:{
  languageId: "aoclang", fileName: "main.aoc", isDirty:true, save: async()=>false,
}}}};
const context = { module: {}, require: name=> name==="vscode"?vscode:require(name) };
vm.runInNewContext(fs.readFileSync(path.join(__dirname,"extension.js"),"utf8"), context);
(async()=>{
 for (const release of [false,true]) await assert.doesNotReject(context.runAocFile(undefined,release));
})().catch(err=>{console.error(err);process.exitCode=1;});
