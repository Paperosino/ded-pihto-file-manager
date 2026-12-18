// Driven by test-agent-team.py in a disposable repository. No model or DSH session.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {join} from "node:path"
import {install} from "./team_guard.mjs"

const [repo,role,tool]=process.argv.slice(2)
const events={}
const ctx={
    on:(name,fn)=>{events[name]=fn},
    workingDirectory:{get:s=>s.cwd},
    subagents:{namesOf:a=>({self:a.label})}
}
install(ctx,repo)
const state=JSON.parse(readFileSync(join(repo,".git/hics-team/active.json")))
const cwd=join(state.dir,role==="audit"?"candidate":role,"repo","hics-files")
const lead={session:{header:{id:"lead"},cwd:join(repo,"hics-files")}}
const label=role+"-"+state.plan.wave
const child={label,session:{cwd,header:{origin:"subagent",parentSession:"lead",id:"child",delegationDepth:1}}}
const call=(agent,name,args={})=>events["tools/pre-execute"](
    {agent,name,arguments:args},()=>({kind:"allow"})).kind
assert.equal(call(child,"read"),"deny")
assert.equal(call(lead,tool,{name:label}),"deny")
assert.equal(call(lead,tool,{name:label,cwd:lead.session.cwd}),"deny")
assert.equal(call(lead,"subagent_fork",{name:label,cwd}),"deny")
assert.equal(call(lead,tool,{name:label,cwd}),"allow")
assert.equal(call(child,"read"),"allow")
const other={session:{header:{id:"other"},cwd:lead.session.cwd}}
assert.equal(call(other,tool,{name:label,cwd}),"deny")
child.session.cwd=lead.session.cwd
assert.equal(call(child,"read"),"deny")
child.session.cwd=cwd
assert.equal(call(child,"subagent"),"deny")
assert.equal(call(child,"bash"),"deny")
assert.equal(call(child,"working_directory"),"deny")
assert.equal(call(child,"edit",{file_path:join(repo,"x")}),"deny")
assert.equal(call(child,"write",{file_path:"../x"}),"deny")
const file=state.plan.tasks.find(t=>t.role===role).files[0]??"qml/A.qml"
assert.equal(call(child,"edit",{file_path:file}),role==="audit"?"deny":"allow")
events["subagent/end"]({id:"child",stopReason:"completed"})
