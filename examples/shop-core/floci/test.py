"""Calls the shop deployed by deploy.py and prints what each utility did."""
import json, os, time, urllib.error, urllib.request
import boto3
kw = dict(endpoint_url="http://localhost:4566", region_name="us-east-1", aws_access_key_id="test", aws_secret_access_key="test")
ddb, sqs, lam, logs = (boto3.client(n, **kw) for n in ["dynamodb","sqs","lambda","logs"])
s = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".shop.json")))
run = str(int(time.time()))[-6:]
lam.update_event_source_mapping(UUID=s["esm"], Enabled=True)
host = s["endpoint"].split("//")[1].split(":")[0]
def call(method, path, body=None):
    req = urllib.request.Request("http://localhost:4566" + path, method=method, headers={"Host": host, "content-type": "application/json"},
        data=json.dumps(body).encode() if body is not None else None)
    try:
        with urllib.request.urlopen(req, timeout=20) as r: return r.status, json.loads(r.read())
    except urllib.error.HTTPError as e: return e.code, json.loads(e.read())
ana = {"client_token":"tok-ana-"+run,"customer_id":"c-1205","country":"EC","tier":"premium","items":[{"sku":"MUG-01","quantity":2,"unit_price":12.5},{"sku":"TEA-07","quantity":1,"unit_price":8.0}]}
luis = {"client_token":"tok-luis-"+run,"customer_id":"c-1250","country":"CO","tier":"free","items":[{"sku":"BAG-03","quantity":1,"unit_price":40}]}
steps = [("new order", "POST", "/orders", ana), ("same request again", "POST", "/orders", ana),
         ("same token, other items", "POST", "/orders", dict(ana, items=[{"sku":"MUG-01","quantity":5,"unit_price":12.5}])),
         ("invalid body", "POST", "/orders", {"client_token":"tok-bad","customer_id":"luis","items":[]}),
         ("second customer", "POST", "/orders", luis), ("unknown order", "GET", "/orders/o-nope", None)]
for label, m, p, b in steps:
    status, body = call(m, p, b)
    short = body.get("message") or {k: body["order"][k] for k in ("order_id","total","shipping_discount_percent")} | {"express": body.get("express_checkout")}
    print(f"{label}: {status} {short}")
sqs.send_message(QueueUrl=s["queue"], MessageBody=json.dumps({"order_id": "broken", "total": -1}))
deadline, statuses, dead = time.time() + 60, {}, []
while time.time() < deadline:
    time.sleep(3)
    for oid in ["o-tok-ana-"+run, "o-tok-luis-"+run]:
        statuses[oid] = call("GET", f"/orders/{oid}")[1].get("status")
    dead += [m["Body"] for m in sqs.receive_message(QueueUrl=s["dlq"], MaxNumberOfMessages=10, VisibilityTimeout=60).get("Messages", [])]
    if all(v == "CONFIRMED" for v in statuses.values()) and dead: break
print("order status after the worker:", statuses)
print("dead letter queue:", dead)
lam.update_event_source_mapping(UUID=s["esm"], Enabled=False)
counts, metrics = {}, {}
for fn in ["shop-api", "shop-worker"]:
    for g in logs.describe_log_groups(logGroupNamePrefix=f"/aws/lambda/{fn}").get("logGroups", []):
        for e in logs.filter_log_events(logGroupName=g["logGroupName"]).get("events", []):
            try: line = json.loads(e["message"])
            except Exception: continue
            if "_aws" in line:
                for d in line["_aws"]["CloudWatchMetrics"][0]["Metrics"]:
                    metrics[d["Name"]] = metrics.get(d["Name"], 0) + sum(line[d["Name"]] if isinstance(line[d["Name"]], list) else [line[d["Name"]]])
            elif "message" in line and "level" in line:
                k = f'{fn}: {line["message"]}'; counts[k] = counts.get(k, 0) + 1
print("log lines:", json.dumps(counts, indent=1))
print("metrics:", metrics)
