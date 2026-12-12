import assert from 'node:assert/strict';
import { editedPayload } from '../ui/src/revisions.ts';
const old = {code:'old',input:'1',ok:true,ran:true,part1:{output:'old value'},diagnostics:[{message:'old'}],generatedRust:'old rust'};
for(const [code,input] of [['new','1'],['old','2']]){
 const current=editedPayload(old,code,input);
 assert.equal(current.code,code);
 assert.equal(current.input,input);
 assert.equal(current.ran,false);
 assert.equal(current.part1,null);
 assert.equal(current.diagnostics.length,0);
 assert.equal(current.generatedRust,'');
}
