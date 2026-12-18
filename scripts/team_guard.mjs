// Project Web overlay. Never read conversation text, credentials or command output.
import {writeFileSync,appendFileSync, lstatSync, readFileSync, realpathSync} from "node:fs"
import {execFileSync} from "node:child_process"
import {dirname, join, resolve} from "node:path"
import {fileURLToPath} from "node:url"
import {createHash} from "node:crypto"

export const name = "hics-team-guard"
export const inject = ["workingDirectory","subagents"]
const root = dirname(dirname(fileURLToPath(import.meta.url)))
const roles = ["engine","ui","tests","audit"]
const reads = new Set(["read","read_image","glob","grep","send_message"])
const writers = new Set(["edit","write"])
const git = (cwd,...args) => execFileSync("git",args,{cwd,encoding:"utf8",timeout:3000,
    stdio:["ignore","pipe","pipe"]}).trimEnd()
function requireThat(value, reason) {
    if (!value) throw new Error(reason)
}
function fileDigest(file) {
    try {
        const info=lstatSync(file)
        requireThat(info.isFile() && info.nlink===1 && realpathSync(file)===file,"unsafe target")
        return createHash("sha256").update(readFileSync(file)).digest("hex")
    } catch (e) {
        if (e.code==="ENOENT") return null
        throw e
    }
}
function dirFor(state,role) {
    const lane=role==="audit"?"candidate":role
    return join(state.dir,lane,"repo","hics-files")
}
function verifyLane(state,role,cwd) {
    const expected=dirFor(state,role)
    requireThat(cwd===expected && realpathSync(cwd)===expected,"cwd must be exactly the assigned lane")
    const lane=role==="audit"?"candidate":role
    const branch="feat/hics-"+state.plan.wave+"-"+lane
    const tip=role==="audit"?state.tip:(state.submitted[role]??state.base)
    requireThat(git(cwd,"rev-parse","--show-toplevel")===dirname(expected) &&
        git(cwd,"rev-parse","--path-format=absolute","--git-common-dir")===state.common &&
        git(cwd,"branch","--show-current")===branch && git(cwd,"rev-parse","HEAD")===tip,
        "worktree, branch or SHA mismatch")
    return tip
}
function event(state,kind,role,fields={}) {
    const row={time:Date.now()/1000,kind,role,...fields}
    appendFileSync(join(state.dir,"dispatch.jsonl"),JSON.stringify(row)+"\n",{mode:0o600})
}
export function install(ctx,repo) {
    const common=git(repo,"rev-parse","--path-format=absolute","--git-common-dir")
    const pending=new Map(),bound=new Map(),live=new Map()
    const active=()=>{
        const s=JSON.parse(readFileSync(join(common,"hics-team","active.json"),"utf8"))
        requireThat(s.common===common && !s.closed && !s.integrated && realpathSync(s.dir)===s.dir,
            "no open registered wave")
        return s
    }
    ctx.on("tools/pre-execute",(exec,next)=>{
        const agent=exec.agent, header=agent?.session?.header
        const child=header?.origin==="subagent" || !!header?.parentSession
        const tool=exec.name, args=exec.arguments??{}
        const spawn=tool==="subagent" || roles.some(r=>tool==="team_"+r)
        const other=tool==="subagent_fork" || tool==="implement_with_flash" || tool==="review_security_with_glm"
        if (!child && !spawn && !other) return next()
        let s,role
        try {
            requireThat(!other && header,"only registered spawn tools may delegate")
            s=active()
            const cwd=ctx.workingDirectory.get(agent.session)
            const label=child?ctx.subagents.namesOf(agent).self:args.name
            role=roles.find(r=>label===r+"-"+s.plan.wave)
            const task=s.plan.tasks.find(t=>t.role===role)
            requireThat(task && role,"use exact name from dispatch")
            const parent=child?header.parentSession:header.id
            requireThat(typeof parent==="string" && parent,"missing lead identity")
            const ticket=[s.dir,parent,label].join(":")
            const owner=join(s.dir,"lead.sha256")
            const fingerprint=createHash("sha256").update(parent).digest("hex")
            if (!child) {
                requireThat(cwd===join(repo,"hics-files") && (tool==="subagent" || tool==="team_"+role),
                            "lead cwd or tool/role mismatch")
                requireThat(!live.has(ticket),"role already running")
                requireThat(git(repo,"rev-parse","HEAD")===s.base && git(repo,"branch","--show-current")===s.branch,
                            "lead checkout moved")
                requireThat(!git(repo,"status","--porcelain"),"lead has uncommitted changes")
                verifyLane(s,role,args.cwd)
                try {writeFileSync(owner,fingerprint,{flag:"wx",mode:0o600})}
                catch (e) {if(e.code!=="EEXIST") throw e}
                requireThat(readFileSync(owner,"utf8")===fingerprint,"different lead owns this wave")
                event(s,"dispatch",role,{tool})
                pending.set(ticket,args.cwd)
            } else {
                requireThat(!spawn && readFileSync(owner,"utf8")===fingerprint && header.delegationDepth===1 && pending.get(ticket)===cwd,
                            "missing dispatch or wrong child cwd")
                requireThat(reads.has(tool) || (role!=="audit" && writers.has(tool)),
                            "leaf shell, cwd changes, nested delegation and unlisted tools are forbidden")
                const old=bound.get(ticket)
                requireThat(!old || old===header.id,"role already belongs to another child")
                const tip=verifyLane(s,role,cwd)
                if (writers.has(tool)) {
                    const path=resolve(cwd,args.file_path)
                    requireThat(task.files.some(f=>join(cwd,f)===path),"write outside assigned files")
                    let parent=dirname(path)
                    while (parent!==cwd) {
                        try {requireThat(realpathSync(parent)===parent,"symlinked directory");break}
                        catch (e) {if(e.code!=="ENOENT")throw e}
                        parent=dirname(parent)
                    }
                    fileDigest(path)
                }
                if (!live.has(ticket)) {
                    event(s,"started",role,{cwd,tip})
                    live.set(ticket,{id:header.id,role,cwd,tip,dir:s.dir,task,started:Date.now()})
                    bound.set(ticket,header.id)
                }
                requireThat(live.get(ticket).tip===tip,"lane changed during child task")
                event(s,"allowed",role,{tool})
            }
        } catch (error) {
            if (s) try {event(s,"denied",role??"unknown",{tool})} catch {}
            return {kind:"deny",reason:"HICS Team: "+error.message+". Use agent_team.py status/dispatch. No main checkout fallback."}
        }
        return next()
    },{prepend:true})
    ctx.on("subagent/end",info=>{
        for (const [ticket,run] of live) {
            if (run.id!==info.id) continue
            live.delete(ticket)
            try {
                const state=active()
                if (state.dir!==run.dir || verifyLane(state,run.role,run.cwd)!==run.tip) continue
                const hashes=Object.fromEntries(run.task.files.map(p=>[p,fileDigest(join(run.cwd,p))]))
                event(state,"ended",run.role,{tip:run.tip,cwd:run.cwd,hashes,reason:info.stopReason,
                      seconds:(Date.now()-run.started)/1000})
            } catch {
                // Missing receipt must block submission. Never change the agent's exit status.
                console.error("HICS Team: failed to seal lane; verify dispatch and worktree")
            }
        }
    })
}
export function apply(ctx) {
    install(ctx,root)
    if (process.env.HICS_TEAM_READY) {
        writeFileSync(process.env.HICS_TEAM_READY,"ready",{mode:0o600})
        delete process.env.HICS_TEAM_READY
    }
    console.error("HICS Team: dispatch guard ready")
}
