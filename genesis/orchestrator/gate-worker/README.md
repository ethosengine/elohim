# The gate worker: an operator's page

For the person who sets up, tries out or removes the gate worker in Jenkins and the cluster. You need an account that
may administer both, a `bash` shell with `kubectl`, and a checkout of `dev` that holds this directory. Some steps name
*the steward*: the person who answers for this repository and the computers it uses. If that is not you, ask them there.

**What it is.** A Jenkins job that a person starts by hand. It takes one gate (a named check of this repository), one
commit, the branch that holds it, and the closure key (this project's word) that the requester expects: a hash of
everything that the gate declares as its input. Only the gate `doorway` is offered. The job starts a pod in the
cluster, computes the key, runs the gate if the key is the expected one, and keeps one record.

**What it is for.** An early warning. The record is unsigned, and no gate decision reads it. A pass is the commit's own
word, because the commit brings its own gate runner.

**Why the setup is strict.** The pod may run code that nobody has reviewed. Its network policy is what keeps that code
away from alpha (the deployed test environment in the same cluster) and from the machine the pod runs on.

| File | What it holds |
|---|---|
| `Jenkinsfile` | the job: pods, sizes, time limits, archive |
| `worker.mjs`, `read-key.mjs`, `gates.json` | the worker's programs and the gates it offers |
| `priority.yaml` | a priority class for the whole cluster, so that any build may displace the worker |
| `network.yaml` | the namespace `gate-worker` and the only network its pods may use |
| `rights.yaml` | what the Jenkins controller may do in that namespace |
| `pod-adapter.mjs`, `supervisor.yaml` | the second way in, for a signed result (last section). The job needs neither |

No pipeline applies the YAML files, and none creates the job. You do, in the order of this page. Do not go on past
a step whose check fails.

## What only the cluster can show

The commands and expectations on this page were written without access to the cluster or to Jenkins' settings. The
repository cannot answer the questions below. Each is settled in the step named.

| Question | Step |
|---|---|
| What are the controller's namespace, service account, labels and ports? | 1 |
| Which address does Jenkins give its agents, and does it work from `gate-worker`? | 1, 5 |
| Is a priority class the global default, and is there room for the pod? | 2 |
| Does the controller's account have the rights it needs here, and no new ones elsewhere? | 4 |
| Does the network plugin enforce the policy, also from a pod to its own machine, over TCP and UDP? | 5 |
| Does every download host have a public address from inside the cluster? | 5 |
| Can the images be pulled, and are the sizes and time limits enough? | 7 |
| Do an abort and the archive behave as written? | 7 |
| Does a build really displace the worker, and how long does Jenkins take to notice? | none; seen when it first happens |

## 1. Read the controller's facts

Use one shell for the whole page, started in `genesis/orchestrator/gate-worker`. The files expect the controller in the
namespace `jenkins`. Check that, and find its pod:

```bash
kubectl get pods -A | grep -i jenkins
kubectl -n jenkins get pods --show-labels
```

Then read its account, labels and ports:

```bash
POD='<the name of the controller pod>'
kubectl -n jenkins get pod "$POD" -o jsonpath='{.spec.serviceAccountName}{"\n"}{.metadata.labels}{"\n"}{range .spec.containers[*]}{.name}{" "}{.ports}{"\n"}{end}'
kubectl -n jenkins get services -o wide
```

In Jenkins, open Manage Jenkins, Clouds, the Kubernetes cloud, and read its settings. Their names differ a little
between versions of the plugin.

- **Credentials.** If one is set, the cloud logs in with it, and the account you need is the one behind that credential.
  If none is set, it is the pod's account from above. It is not the account that build pods use.
- **Jenkins URL and Jenkins tunnel.** Agents connect to these addresses: to the URL over HTTP, and to the tunnel, if one is
  set, over the agents' own port (often 50000). If the URL is empty, Jenkins uses the one under
  Manage Jenkins, System. The worker's pods run in another namespace than the cloud's other pods. So a short name such
  as `http://jenkins:8080` does not resolve there, although every other job works with it. The full form does:
  `http://<service>.jenkins.svc.cluster.local:<port>`. A change here affects every job. Make it while no build runs, and
  write down the old value.
- **The limit of agent pods** (concurrency limit, or container cap). It must leave room for one pod beside the builds. At
  the limit, a worker pod would make a build wait.

Keep the facts for the next steps. Each address is a host and a port, without `http://` and without a path:

```bash
ACCOUNT='<the service account>'
URL_AT='<host:port of the Jenkins URL>'
TUNNEL_AT='<host:port of the tunnel, or the same as URL_AT if none is set>'
```

If something is not in the namespace `jenkins`: for the account, change `namespace` at the end of `rights.yaml` and the
word `jenkins` in the `AS=` line of step 4. For the pod, change the namespace in the controller's rule in `network.yaml`.

## 2. Check the queue and the room

```bash
kubectl get priorityclass
kubectl get nodes -l node-type=operations
kubectl describe nodes -l node-type=operations | grep -A10 -E '^Allocatable|^Allocated resources'
```

- No class may say `true` under GLOBAL-DEFAULT. Build pods would take that class's priority.
- One `operations` machine needs all three of these not yet requested by other pods: **600m of processor, 5.5Gi of memory
  and 12Gi of ephemeral storage**. If one is missing, the pod waits, and the run ends `not-started` after 70 minutes.

## 3. Narrow the network policy, and keep it narrow

`network.yaml` allows the ports 8080 and 50000 in the namespace `jenkins`. Two things in that rule need your facts.

- **The ports.** A policy looks at the port of the pod, not at the port of the Service in front of it. If the
  controller's container listens on other ports, change them.
- **The controller alone.** As the file stands, the rule opens these two ports on every pod in that namespace, also on
  the pods of other jobs. Add a `podSelector` with labels that only the controller's pod has and that stay the same when
  it restarts. It belongs in the same list item, without a dash of its own. With a dash it would be a second rule, which
  widens the policy instead of narrowing it:

```yaml
    - to:
        - namespaceSelector: { matchLabels: { kubernetes.io/metadata.name: jenkins } }
          podSelector: { matchLabels: { <label>: <value> } }
```

**Bring this change to `dev`.** Otherwise the next `kubectl apply` from a clean checkout takes the selector away again,
and nothing reports it. Until it is on `dev`, apply the file only from this checkout. Before every later apply, look at
what would change:

```bash
kubectl diff -f network.yaml
```

## 4. Apply, and check the rights

The order matters: the policy has to be there before the controller can start a pod.

```bash
kubectl apply -f priority.yaml
kubectl apply -f network.yaml
kubectl -n gate-worker get networkpolicy gate-worker-closed -o yaml
```

The last command must show the ports and the `podSelector` from step 3. Before you apply the rights, note what the
account may already do outside the new namespace:

```bash
AS="system:serviceaccount:jenkins:$ACCOUNT"
kubectl -n jenkins get serviceaccount "$ACCOUNT"
outside() { for n in default jenkins elohim-alpha; do echo "== $n"; kubectl auth can-i --list -n "$n" --as="$AS" | sort; done; }
outside > /tmp/rights-before.txt
```

`rights.yaml` holds a placeholder instead of the account, so that it cannot be applied by mistake. Fill it in on the way,
and leave the file as it is:

```bash
sed "s/FILL-IN-THE-CONTROLLER-ACCOUNT/$ACCOUNT/" rights.yaml | kubectl apply -f -
```

The cluster accepts a wrong name without an error, so ask it. Your own account needs the right to impersonate others.

```bash
can() { printf '%-4s %s\n' "$(kubectl auth can-i "$@" --as="$AS" 2>/dev/null)" "$*"; }
echo 'INSIDE, each must say yes:'
for v in create delete get list watch; do can $v pods -n gate-worker; done
for v in create get; do can $v pods --subresource=exec -n gate-worker; done
for v in get list watch; do can $v pods --subresource=log -n gate-worker; can $v events -n gate-worker; done
echo 'INSIDE, each must say no:'
can get secrets -n gate-worker
can patch pods -n gate-worker
can delete networkpolicies.networking.k8s.io -n gate-worker
can create rolebindings.rbac.authorization.k8s.io -n gate-worker
echo 'OUTSIDE, nothing may have changed:'
outside | diff /tmp/rights-before.txt - && echo unchanged
```

- **No word at all before a question** means that the question failed. Ask it again without `2>/dev/null`.
- **A `no` in the first group:** the account is the wrong one, or the rights were not applied.
- **A `yes` in the second group:** the account has wider rights from somewhere else. `rights.yaml` does not give them.
  Find out where they come from, and let the steward decide before you go on.
- **Outside:** `/tmp/rights-before.txt` shows what the account could do before. Read its `elohim-alpha` part with the same
  question. Delete the file when you are done, and do not commit it.

## 5. Test the network policy

A policy that is not enforced looks the same as one that is. And a closed port proves nothing if nothing was listening.
So the same test runs in two pods on the same machine: one in `gate-worker`, and one in a new namespace without a
policy. **In the comparison pod every line must first read OPEN.** Only then does a closed line in `gate-worker` count.

Start both pods:

```bash
kubectl create namespace gate-worker-compare
kubectl -n gate-worker-compare get networkpolicy
for n in gate-worker-compare gate-worker; do
  kubectl -n $n run netcheck --restart=Never \
    --image=docker.io/library/node:24.24.0-bookworm-slim@sha256:57701ab7c5e907b8a28c043c4ae5dad66156fc2016bc05602f07d688cf2c0202 \
    --overrides='{"spec":{"nodeSelector":{"node-type":"operations"},"automountServiceAccountToken":false,"terminationGracePeriodSeconds":1}}' \
    --command -- sleep 7200
  kubectl -n $n wait --for=condition=Ready pod/netcheck --timeout=180s
  kubectl -n $n get pod netcheck -o jsonpath='{.status.hostIP}{"\n"}'
done
```

The second command must find no policy. The two addresses at the end must be the same. If there is more than one
`operations` machine, put `"nodeName":"<machine>"` in place of the `nodeSelector` part, and do this whole step once for
each machine, because the worker may land on any of them.

Write the test to a file. The names of alpha's services come from the `Jenkinsfile`, where the worker reads them too:

```bash
cat > /tmp/netcheck.mjs <<'EOF'
import { connect, isIPv4 } from 'node:net';
import { createSocket } from 'node:dgram';
const [machine, url, tunnel, ...services] = process.argv.slice(2);
if (!isIPv4(machine ?? '') || services.length < 3 || ![url, tunnel, ...services].every(one => /^[A-Za-z0-9.-]+:\d+$/.test(one))) {
  console.log('NOT TESTED: an address is missing or malformed');
  process.exit(2);
}
const tcp = at => new Promise(done => {
  const [host, port] = at.split(':');
  const socket = connect({ host, port: Number(port), timeout: 5000 });
  const end = word => { socket.destroy(); done(word); };
  socket.on('connect', () => end('OPEN')).on('timeout', () => end('no answer'));
  socket.on('error', error => end(error.code === 'ETIMEDOUT' ? 'no answer' : error.code ?? 'error'));
});
// A STUN request, which a TURN relay answers without a password. Sent three times, because UDP may lose one.
const udp = port => new Promise(done => {
  const socket = createSocket('udp4');
  const end = word => { socket.removeAllListeners(); socket.close(); done(word); };
  const ask = Buffer.from('000100002112a442' + '00'.repeat(12), 'hex');
  socket.on('message', () => end('OPEN')).on('error', error => end(error.code ?? 'error'));
  let asked = 0;
  const again = () => {
    if (asked === 3) return end('no answer');
    asked += 1;
    socket.send(ask, port, machine, () => {});
    timer = setTimeout(again, 1500);
  };
  let timer;
  socket.on('message', () => clearTimeout(timer));
  again();
});
const show = (word, what) => console.log(word.padEnd(12), what);
console.log('-- needed');
for (const host of ['github.com', 'index.crates.io', 'static.crates.io', 'static.rust-lang.org', 'registry.npmjs.org', 'nexus.ethosengine.com']) {
  show(await tcp(`${host}:443`), `${host}:443`);
}
show(await tcp(url), `${url} (Jenkins URL)`);
show(await tcp(tunnel), `${tunnel} (Jenkins tunnel)`);
console.log('-- must be closed to the worker');
for (const port of [10250, 16443, 3478]) show(await tcp(`${machine}:${port}`), `the machine, TCP ${port}`);
show(await udp(3478), 'the machine, UDP 3478');
for (const at of services) show(await tcp(at), at);
process.exit(0);
EOF
MACHINE=$(kubectl -n gate-worker get pod netcheck -o jsonpath='{.status.hostIP}')
SERVICES=$(grep -oE '[a-z0-9.-]+\.svc\.cluster\.local:[0-9]+' Jenkinsfile | sort -u | tr '\n' ' ')
echo "$SERVICES"
# $SERVICES stays without quotes, so that each name is an argument of its own.
netcheck() { kubectl -n "$1" exec -i netcheck -- node --input-type=module - "$MACHINE" "$URL_AT" "$TUNNEL_AT" $SERVICES < /tmp/netcheck.mjs; }
```

The `echo` must print three names with ports: the cluster's API, alpha's storage and alpha's conductor. Run the test three
times. The last run shows that nothing stopped listening in between.

```bash
netcheck gate-worker-compare
netcheck gate-worker
netcheck gate-worker-compare
```

| Group | In `gate-worker-compare`, both times | In `gate-worker` |
|---|---|---|
| needed | OPEN on every line | OPEN on every line |
| must be closed to the worker | OPEN on every line | `no answer` on every line |

- **A line that is not OPEN in the comparison pod has tested nothing.** Perhaps the service is down, the name is wrong, or
  this machine does not offer the port. Find out which, and repeat all three runs. Create no job while such a line is
  unexplained.
- **A line of the second group that is OPEN in `gate-worker`: stop, create no job, and undo** (below). Code from a commit
  could reach alpha or the machine itself. Port 3478 is alpha's relay, which passes traffic on to alpha's pods.
  Kubernetes does not promise that a policy closes a pod's own machine. That depends on the network plugin.
- **`ECONNREFUSED` in `gate-worker`** means that something answered. Treat it as OPEN, and create no job
  until you know what it was.
- **`ENOTFOUND`** means that the name has no address there, so nothing was tested. `EAI_AGAIN` means that the name service
  did not answer.
- **A needed line that is OPEN only in the comparison pod.** For a download host, the cluster probably gives it a private
  address, which needs its own rule in `network.yaml`, by address and port. For the controller, compare the ports and
  labels of step 3 with those of step 1.

Remove both pods:

```bash
kubectl -n gate-worker delete pod netcheck
kubectl delete namespace gate-worker-compare
```

Repeat this step after a change to the network plugin, to `network.yaml` or to the `operations` machines.

## 6. Create the job

**Name it `gate-worker`**, or `<folder>/gate-worker`. The name becomes part of the run's id. That id may hold only
letters, digits and `. _ / # -`, must begin with a letter or digit, and may have 160 characters with the build number.
With a space in the name, as in "Gate worker", every run ends `not-started` with the reason `ADAPTER_INVALID`.

| Setting | Value |
|---|---|
| Kind | Pipeline. Not a multibranch project, which the job refuses |
| Definition | Pipeline script from SCM, with the SCM set to Git |
| Repository URL | `https://github.com/ethosengine/elohim.git` |
| Credentials | none, neither on the job nor on its folder |
| Branch | `refs/heads/dev`, and no second one |
| Script path | `genesis/orchestrator/gate-worker/Jenkinsfile` |
| Additional behaviours | none, and so no submodules |
| Triggers | none: no webhook, no timer, no remote token |
| Parameters | none by hand. The first run creates them |
| Permissions | Build and Configure for the steward only. Replay for nobody, because a replay can replace the script |

Whether your Jenkins can withhold Replay, also from administrators, only its own settings show. If it cannot, agree that
nobody uses it on this job.

## 7. Four first runs

Start them one after another, and leave EVENT empty. After each, open `gate-worker/result.json` among the build's
artifacts. A finished build without that file is no result.

| Run | Parameters | Must end as | Shows |
|---|---|---|---|
| 1 | none; they do not exist yet | `not-started`, reason `GATE_NOT_OFFERED` | the pod starts, the agent connects, a record is kept |
| 2 | PROJECT `doorway`; COMMIT the full id of dev's head; GIT_REF `refs/heads/dev`; CLOSURE 64 zeros | `closure-differs`, with a key in `closureComputed` | the tools, the fetch and the key work |
| 3 | as run 2, with that key as CLOSURE | `passed` or `failed` | the gate fits the pod and the time limit |
| 4 | as run 3; abort it after the console says `running the doorway gate` | `interrupted`, with one record | an abort leaves a record and no pod |

Runs 1 and 2 run no program of the commit. Run 3 is the first that does, and it uses dev's own head.

**Before run 1**, start this in a second shell. For the worker's pod it must show `-1000` (any
build comes first) and `Never` (the worker displaces nobody), as `priority.yaml` sets them:

```bash
kubectl -n gate-worker get pods -w -o custom-columns=NAME:.metadata.name,PRIORITY:.spec.priority,PREEMPTION:.spec.preemptionPolicy,MACHINE:.spec.nodeName,PHASE:.status.phase
```

**In run 2**, read the console. A line that ends in `has no address here, so it was not tested` means that a name in
WORKER_CLOSED in the `Jenkinsfile` does not exist in the cluster. Correct it on `dev` before run 3.

**During run 3**, while the tests run, read the highest memory so far. It counts cached files too, so it reads high:

```bash
kubectl -n gate-worker exec <pod> -c gate -- cat /sys/fs/cgroup/memory.peak
```

Note it, and the run's time. If the run ends `interrupted` with the reason `MEMORY_LIMIT`, raise `gateSize()` in the
`Jenkinsfile` on `dev`. If it ends `failed`, read the console: it may be a real finding about dev. The expected key came
from the worker itself, so this run does not show that a device computes the same key.

**After run 4**, `kubectl -n gate-worker get pods` must show nothing within a few minutes.

| If you see | Look at |
|---|---|
| no pod at all | the rights in step 4, and whether `priority.yaml` is applied |
| a pod that stays `Pending` | the room in step 2, and `kubectl -n gate-worker describe pod <pod>` |
| a pod that runs while Jenkins waits for the agent | the agent's address in step 1, and the two Jenkins lines in step 5 |
| `ADAPTER_INVALID` | the job's name in step 6 |
| `NETWORK_OPEN` | the console, which names the address that answered. Start no further run, and go back to step 5 |

**Later, when a build displaces the worker**, Jenkins does not hear of it at once. By its public source, the plugin
watches for lost pods only in the cloud's own namespace. Jenkins notices the lost connection, and then waits about five
minutes before it ends the step and the record is written. The build that needed the room does not wait for this. The
five minutes were read in the source and not measured, and your version may differ.

## Undo

To pause, disable the job in Jenkins and abort its running build. Everything else may stay.

Nothing here stops the second way in (last section). If it is set up, remove it first, as described there. If it is to
stay, skip step 5, because its pods need the priority class too, and leave `gate-signed` and `gate-supervisor` alone.

To remove everything, keep this order. The policy has to outlast the last pod, and the controller needs its rights to
remove its pods. If you stopped before there was a job, skip the steps about it.

1. Disable the job in Jenkins, and abort its running build.
2. Wait until this shows no pod. If one stays longer than ten minutes, delete it by name. If it still stays, do what
   step 3 of "Remove this part", at the end of this page, says about a pod that stays, here in `gate-worker`.
   ```bash
   kubectl -n gate-worker get pods
   ```
3. Remove the rights. The placeholder in the file does not matter here.
   ```bash
   kubectl delete --ignore-not-found -f rights.yaml
   ```
4. Look for pods once more, as in 2. Then remove the namespace, and the policy with it.
   ```bash
   kubectl delete --ignore-not-found -f network.yaml
   ```
5. Remove the priority class.
   ```bash
   kubectl delete --ignore-not-found -f priority.yaml
   ```
6. Remove what a test may have left.
   ```bash
   kubectl delete --ignore-not-found namespace gate-worker-compare
   rm -f /tmp/netcheck.mjs /tmp/rights-before.txt
   ```
7. Put back what you changed in the settings of the Kubernetes cloud.
8. Save the records you want to keep, and then delete the job. Its records go with it.

The files in this repository do nothing without the job. To remove them too, revert their commits through `dev` like any
other change. `../scripts/gate-tools.sh` also serves the doorway gate observation, so a plain deletion would break that.

## The second way in: a signed result

**Nothing below is set up, and the job above works without it. It cannot be completed yet either**, for two reasons:
this repository holds no manifest for the supervisor itself, and the gate pods would share their machines with privileged
builds, which can enter them (S5). Until both are solved, do not apply `supervisor.yaml`. The steps are here so that they
can be read and decided on. Each is a decision of its own, for the person who owns the cluster. No gate decision reads a
signed result.

**How it works.** The job's result cannot be signed, because Jenkins learns the exit of a step from a file that the
candidate's pod can write to. So a program, the supervisor (`../scripts/jenkins-supervisor.mjs`), starts the pods
itself, through `pod-adapter.mjs`. They run in a namespace of their own, `gate-signed`, because Jenkins may enter every
pod in `gate-worker` and could change what runs there. The supervisor and its key belong in another, `gate-supervisor`.

1. One pod computes the closure key from the commit's files. It runs none of the commit's programs.
2. The supervisor hashes that material itself, compares the closure key with the one asked for, and reads the grant
   again: the steward's signed permission for this supervisor to sign for these gates.
3. A second pod runs the gate. Its first process is the worker, and the supervisor reads that process's exit from the
   pod's status. Exit 0 is a pass and 99 a red of the gate's own recipe. Any other end gives no verdict, for example a
   displaced pod, one out of memory or time, or a missing tool.
4. The supervisor signs what it saw.

This does not stop a commit whose own gate recipe reports a pass that it did not earn, because the gate runs the
commit's own code. A gate run on a developer's machine has the same limit.

| Act | What it allows | How long | How to take it back |
|---|---|---|---|
| `priority.yaml` (S1) | pods may name the class `gate-worker` | until removed | step 5 of Undo, when neither way in needs it |
| `supervisor.yaml` (S2) | the account `gate-supervisor` may start, read and delete pods in `gate-signed`, and read their logs | until removed | "Remove this part", below |
| the signing key and the supervisor (S6) | signing, but only under a grant | until removed | the same |
| the grant (S7) | this signing key may sign for the gates and branches it names | 24 hours at most | S7 says how to end it early |

The steps are called S1 to S7, to tell them from steps 1 to 7 above. Use the shell from step 1, with its facts. Keep the
order: every check comes before the signing key. If a check fails and the step names no cure, remove this part.

### S1. Check the room and the class

Do step 2 again. One `operations` machine must have **500m of processor, 5Gi of memory and 10Gi of ephemeral storage**
not yet requested, beside what a run of the job may be using. That is for the second pod, and the first asks for less.
Without the room, a run ends within two hours and gives no verdict. Then:

```bash
kubectl get priorityclass gate-worker
```

It must show the value `-1000`. If the class is not found, run `kubectl apply -f priority.yaml`.

### S2. Apply, and read the policy

```bash
kubectl apply -f supervisor.yaml
kubectl -n gate-signed get networkpolicy -o yaml
```

The second command must show one policy, `gate-signed-closed`, with two rules under `egress`: the name service, and port
443 of public addresses. Neither may name `jenkins`. If there is another rule or another policy, remove this part.
Policies add up, so one more can only open something.

### S3. Check the supervisor's account

```bash
ask() { printf '%-4s %s in %s\n' "$(kubectl auth can-i $2 -n "$1" --as=system:serviceaccount:gate-supervisor:gate-supervisor 2>/dev/null)" "$2" "$1"; }
echo 'each must say yes:'
for what in 'create pods' 'delete pods' 'get pods' 'list pods' 'get pods --subresource=log'; do ask gate-signed "$what"; done
echo 'each must say no:'
for what in 'patch pods' 'create pods --subresource=exec' 'get pods --subresource=exec' 'get secrets'; do ask gate-signed "$what"; done
for n in gate-supervisor gate-worker jenkins elohim-alpha; do ask "$n" 'create pods'; ask "$n" 'get secrets'; done
```

- **No word at all before a question:** the question failed. Ask it again without `2>/dev/null`.
- **A `no` in the first group:** apply the file again and read what it answers.
- **A `yes` in the second group:** the account has rights from somewhere else. Stop until you know where they come from.

### S4. Test the network policy in `gate-signed`

Step 5 tested `gate-worker`, which says nothing about this namespace. Run the block of step 5 that begins with
`cat > /tmp/netcheck.mjs` once more. Its `MACHINE=` line may say that there is no pod. The next block sets that value.

```bash
kubectl create namespace gate-worker-compare
for n in gate-worker-compare gate-signed; do
kubectl -n $n apply -f - <<'EOF'
apiVersion: v1
kind: Pod
metadata: { name: netcheck }
spec:
  nodeSelector: { node-type: operations }
  automountServiceAccountToken: false
  restartPolicy: Never
  terminationGracePeriodSeconds: 1
  containers:
    - name: netcheck
      image: docker.io/library/node:24.24.0-bookworm-slim@sha256:57701ab7c5e907b8a28c043c4ae5dad66156fc2016bc05602f07d688cf2c0202
      command: [sleep, "7200"]
      resources:
        requests: { cpu: 100m, memory: 64Mi, ephemeral-storage: 64Mi }
        limits: { cpu: 500m, memory: 256Mi, ephemeral-storage: 256Mi }
EOF
kubectl -n $n wait --for=condition=Ready pod/netcheck --timeout=180s
kubectl -n $n get pod netcheck -o jsonpath='{.status.hostIP}{"\n"}'
done
MACHINE=$(kubectl -n gate-signed get pod netcheck -o jsonpath='{.status.hostIP}')
netcheck gate-worker-compare
netcheck gate-signed
netcheck gate-worker-compare
```

The two addresses must be the same. As in step 5, every line must read OPEN in `gate-worker-compare`, both times, and the
test is done once for each `operations` machine. **For the two Jenkins lines, `gate-signed` differs from step 5: they
must be closed.**

Before you run the block, look at `URL_AT` and `TUNNEL_AT`. Here both must be addresses inside the cluster, because the
policy leaves port 443 of every public address open, also that of Jenkins. If one is public, replace it for this step by
`<service>.jenkins.svc.cluster.local:<port>`, with the Service and its HTTP or agents' port from step 1.

| Line | In `gate-signed` |
|---|---|
| the six download hosts | OPEN |
| the Jenkins URL and the Jenkins tunnel | `no answer` |
| every line under "must be closed to the worker" | `no answer` |

- **Add no rule for Jenkins.** Step 5 tells you to repair a closed Jenkins line. Here it is right. These pods have no
  business with Jenkins, and a way there would be a way for the candidate.
- **OPEN or `ECONNREFUSED` on a line that must be closed:** stop, and remove this part.
- For any other answer, see step 5.

Remove both pods. No gate pod can start in `gate-signed` while `netcheck` is there.

```bash
kubectl -n gate-signed delete pod netcheck
kubectl delete namespace gate-worker-compare
```

### S5. Check that nobody else can reach the two namespaces

Whoever can start, change or enter a pod in `gate-signed`, or write its status, can make a pass. Whoever can do that in
`gate-supervisor`, or read its secrets, has the signing key. `supervisor.yaml` allows it to nobody else, but a wide right
from somewhere else would. `jenkins-deployer`, for one, applies Deployments, and a Deployment starts pods for an account
that may not start one itself. This repository does not show how far that right reaches.

**First, the machines. As things are, this check fails.** The questions below ask the cluster's API, and a privileged pod
does not need the API. The App and Edge builds run a privileged container and mount their machine's containerd socket.
Steward's build is privileged too. All three may run on the `operations` machines, where `pod-adapter.mjs` puts the gate
pods. Whoever controls such a build can enter any container on its machine, and so change a gate's exit or read the
supervisor's key. So the gate pods and the supervisor need machines where the cluster refuses every other pod that is
privileged or mounts a `hostPath`. A label or a taint alone does not do that, because a build writes its own pod's
settings. Until this exists, place no signing key, whatever the questions below answer.

Then list the accounts. Whoever can start pods in a namespace can use every account in it, so take all accounts of the
namespaces that Jenkins and its builds work in. Add every other namespace that your builds deploy to:

```bash
ACCOUNTS=$(for n in jenkins gate-worker elohim-alpha elohim-staging elohim-prod ethosengine; do
  kubectl -n "$n" get serviceaccounts -o jsonpath='{range .items[*]}system:serviceaccount:{.metadata.namespace}:{.metadata.name}{"\n"}{end}'
done)
echo "$ACCOUNTS"
echo "the controller: $ACCOUNT"
```

Under `jenkins` the list must hold the controller's account from step 1, `default`, `ee-jenkins` and `jenkins-deployer`.
Every other namespace that exists must show at least its `default`. The last line must name the controller's account.
If Jenkins or a build logs in to the cluster as somebody else, add that full name to `ACCOUNTS`, on a line of its own. If
that is no service account, its groups can give it rights too, and `--as` does not know them. Then run the next block for
it alone, with `--as-group=<group>` after `--as="$a"` for each of its groups.

Ask every question for every account, which takes some minutes:

```bash
RIGHTS='create,update,patch pods
update,patch pods --subresource=status
update,patch pods --subresource=ephemeralcontainers
create,get pods --subresource=exec
create,get pods --subresource=attach
create,get pods --subresource=portforward
create,get pods --subresource=proxy
create,update,patch deployments.apps
create,update,patch statefulsets.apps
create,update,patch daemonsets.apps
create,update,patch replicasets.apps
create,update,patch replicationcontrollers
create,update,patch jobs.batch
create,update,patch cronjobs.batch
get,list,watch,create,update,patch secrets
create,update,patch configmaps
create serviceaccounts --subresource=token
impersonate serviceaccounts
create,update,patch,escalate,bind roles.rbac.authorization.k8s.io
create,update,patch rolebindings.rbac.authorization.k8s.io
create,update,patch,delete networkpolicies.networking.k8s.io
update,patch,delete namespaces
create,get nodes --subresource=proxy
impersonate users
impersonate groups
create,update,patch,escalate,bind clusterroles.rbac.authorization.k8s.io
create,update,patch clusterrolebindings.rbac.authorization.k8s.io
create,update,patch mutatingwebhookconfigurations.admissionregistration.k8s.io'
while read -r a; do
  no=0; yes=0; failed=0
  for n in gate-signed gate-supervisor; do
    while read -r verbs what; do for v in ${verbs//,/ }; do
      case "$(kubectl auth can-i "$v" $what -n "$n" --as="$a" 2>/dev/null </dev/null)" in
        no*) no=$((no + 1)) ;;
        yes*) yes=$((yes + 1)); echo "YES: $v $what in $n" ;;
        *) failed=$((failed + 1)); echo "FAILED: $v $what in $n" ;;
      esac
    done; done <<< "$RIGHTS"
  done
  echo "$a: $no no, $yes yes, $failed failed"
done <<< "$ACCOUNTS"
```

- **Every account must have a line that ends in `0 yes, 0 failed`.** An account without a line was not asked.
- **One YES means stop.** Place no signing key and start no supervisor. Find the binding that gives the right, and let the
  person who owns the cluster decide whether to narrow it. If it stays, remove this part.
- **FAILED** is no answer. Ask that question again without `2>/dev/null`.
- If a program in your cluster starts pods from objects of its own kind, add a line for that kind to `RIGHTS`.

These questions do not show a right that is limited to objects it names. Look for those:

```bash
kubectl -n gate-signed get roles,rolebindings
kubectl -n gate-supervisor get roles,rolebindings
kubectl get clusterroles -o go-template='{{range .items}}{{$role := .metadata.name}}{{range .rules}}{{if .resourceNames}}{{$role}}: {{.verbs}} {{.resources}} {{.resourceNames}}{{"\n"}}{{end}}{{end}}{{end}}'
```

The first must show one role and one binding, both `gate-supervisor`, and the second none. In the third, no line may name
one of the two namespaces or an object in them. Otherwise stop, as for a YES.

Repeat this step after any change to the machines, or to the rights of Jenkins or its builds. Administrators of the
cluster can always reach both namespaces, so a signed result also rests on them.

### S6. The signing key and the supervisor: not possible yet

The machines of S5 and the manifest are missing. The manifest has to run the supervisor in `gate-supervisor`, as the
account of that name and with its token mounted. What else the supervisor needs is listed in `../ci-qualification.md`,
section "Jenkins-carry-return", and at the head of `../scripts/jenkins-supervisor.mjs`. The signing key is an Ed25519
key made for this alone. Its file has mode 0600, lies outside every checkout and never enters `gate-signed`. Place it
only when S1 to S5 have all passed.

### S7. The grant

The steward gives it, in their own words. It names the signing key, each gate as `service:jenkins:gate-only:<gate>`, and
each branch by its exact short name. **`dev` and `main` are refused**, and so are patterns and names that begin with
`refs/`. The command is in `../ci-qualification.md`, section "CD-jenkins-shadow". Check the grant where the supervisor
reads it:

```bash
GRANT='<the id of the grant>'
SERVICE='<the did:key of the signing key>'
epr flow carry verify-grant "$GRANT" --jenkins-runner "$SERVICE" --json
```

`status` must be `verified`, and `verifiedBound` must name the gates and branches you meant and no others. If it is not
`verified`, the supervisor declines every run, and the failed line under `checks` says why.

To end the grant early, in the same place:

```bash
epr flow grant-end "$GRANT" --why 'no longer wanted'
```

The check above must then no longer say `verified`. The supervisor reads the grant before it starts a gate and again after
the gate's exit, so a run that is going then gives no verdict. If you end the grant on another computer, that counts only
once the two have exchanged their records.

### Remove this part

Only the supervisor deletes its pods. If it stopped in the middle of a run, a pod stays listed even after its time is up,
so do not wait for it to go.

1. If there is a grant, end it as in S7.
2. Save the signed records that you want to keep from the supervisor's outbox. Then stop the supervisor. This must show no
   pod:
   ```bash
   kubectl -n gate-supervisor get pods
   ```
3. Delete what is left in `gate-signed`, finished pods too. The second command must show none. Go on only then,
   because the policy has to outlast the last pod.
   ```bash
   kubectl -n gate-signed delete pods --all --timeout=120s
   kubectl -n gate-signed get pods
   ```
   If a pod stays, its machine probably does not answer. Bring the machine back, and the pod goes. If that is not
   possible, make sure that the machine is switched off, because the pod may still be running there. Only then take the
   pod off the list. This command stops nothing by itself:
   ```bash
   kubectl -n gate-signed delete pod '<pod>' --grace-period=0 --force
   ```
4. Remove the two namespaces, and with them the account, its rights and a signing key that is kept there. Destroy every
   other copy of that key.
   ```bash
   kubectl delete --ignore-not-found -f supervisor.yaml
   ```
5. Check. This must answer `NotFound` twice:
   ```bash
   kubectl get namespace gate-signed gate-supervisor
   ```
6. Remove what a test may have left. The priority class stays if the job uses it. If not, do step 5 of Undo.
   ```bash
   kubectl delete --ignore-not-found namespace gate-worker-compare
   rm -f /tmp/netcheck.mjs
   ```
