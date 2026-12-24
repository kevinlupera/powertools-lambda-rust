"""Deploys the shop example to Floci (http://localhost:4566): DynamoDB tables, SQS queue with a
dead-letter queue, SSM parameters, a secret, AppConfig flags, both functions and an HTTP API."""
import io, json, os, sys, time, zipfile
import boto3

HERE = os.path.dirname(os.path.abspath(__file__))
STATE = os.path.join(HERE, ".shop.json")
TARGET = os.path.join(HERE, "..", "..", "..", "target", "x86_64-unknown-linux-musl", "release")


def zip_of(name):
    """The release binary of `name`, zipped as `bootstrap`."""
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as archive:
        info = zipfile.ZipInfo("bootstrap")
        info.external_attr = 0o755 << 16
        archive.writestr(info, open(os.path.join(TARGET, name), "rb").read())
    return buffer.getvalue()

kw = dict(endpoint_url="http://localhost:4566", region_name="us-east-1", aws_access_key_id="test", aws_secret_access_key="test")
c = lambda n: boto3.client(n, **kw)
ssm, sm, ac, ddb, sqs, lam, gw, logs = (c(n) for n in ["ssm","secretsmanager","appconfig","dynamodb","sqs","lambda","apigatewayv2","logs"])
stamp = str(int(time.time()))
orders_table, idem_table = f"shop-orders-{stamp}", f"shop-idempotency-{stamp}"
ddb.create_table(TableName=orders_table, BillingMode="PAY_PER_REQUEST",
    AttributeDefinitions=[{"AttributeName":"order_id","AttributeType":"S"}], KeySchema=[{"AttributeName":"order_id","KeyType":"HASH"}])
ddb.create_table(TableName=idem_table, BillingMode="PAY_PER_REQUEST",
    AttributeDefinitions=[{"AttributeName":"id","AttributeType":"S"}], KeySchema=[{"AttributeName":"id","KeyType":"HASH"}])
dlq = sqs.create_queue(QueueName=f"shop-dlq-{stamp}")["QueueUrl"]
dlq_arn = sqs.get_queue_attributes(QueueUrl=dlq, AttributeNames=["QueueArn"])["Attributes"]["QueueArn"]
q = sqs.create_queue(QueueName=f"shop-orders-{stamp}", Attributes={"VisibilityTimeout":"3",
    "RedrivePolicy": json.dumps({"deadLetterTargetArn": dlq_arn, "maxReceiveCount": "2"})})["QueueUrl"]
q_arn = sqs.get_queue_attributes(QueueUrl=q, AttributeNames=["QueueArn"])["Attributes"]["QueueArn"]
secret = f"shop/payment-key-{stamp}"
sm.create_secret(Name=secret, SecretString="sk_test_0123456789")
path = f"/shop-{stamp}"
for k, v in {"orders-table": orders_table, "orders-queue-url": q, "idempotency-table": idem_table, "payment-secret": secret}.items():
    ssm.put_parameter(Name=f"{path}/{k}", Value=v, Type="String", Overwrite=True)
def find(items, name):
    return next((item for item in items if item["Name"] == name), None)


# AppConfig resolves the application and environment by name, so reuse them between runs.
app = find(ac.list_applications()["Items"], "shop") or ac.create_application(Name="shop")
env = find(ac.list_environments(ApplicationId=app["Id"])["Items"], "prod") or ac.create_environment(
    ApplicationId=app["Id"], Name="prod")
prof = find(ac.list_configuration_profiles(ApplicationId=app["Id"])["Items"], "features") or \
    ac.create_configuration_profile(ApplicationId=app["Id"], Name="features", LocationUri="hosted")
ver = ac.create_hosted_configuration_version(ApplicationId=app["Id"], ConfigurationProfileId=prof["Id"],
    Content=open(os.path.join(HERE, "..", "config", "features.json"), "rb").read(), ContentType="application/json")
strat = ac.create_deployment_strategy(Name=f"now-{stamp}", DeploymentDurationInMinutes=0, GrowthFactor=100, ReplicateTo="NONE", FinalBakeTimeInMinutes=0)
ac.start_deployment(ApplicationId=app["Id"], EnvironmentId=env["Id"], DeploymentStrategyId=strat["Id"],
    ConfigurationProfileId=prof["Id"], ConfigurationVersion=str(ver["VersionNumber"]))
variables = {"POWERTOOLS_SERVICE_NAME": "shop", "POWERTOOLS_METRICS_NAMESPACE": "Shop",
             "SHOP_PARAMETERS_PATH": path, "APPCONFIG_ENVIRONMENT": "prod"}
arns = {}
for name in ["shop-api", "shop-worker"]:
    try: lam.delete_function(FunctionName=name)
    except Exception: pass
    fn = lam.create_function(FunctionName=name, Runtime="provided.al2023", Handler="bootstrap",
        Role="arn:aws:iam::000000000000:role/lambda", Code={"ZipFile": zip_of(name)},
        MemorySize=128, Timeout=10, TracingConfig={"Mode": "Active"}, Environment={"Variables": variables})
    arns[name] = fn["FunctionArn"]
    for _ in range(30):
        if lam.get_function(FunctionName=name)["Configuration"].get("State") == "Active": break
        time.sleep(1)
esm = lam.create_event_source_mapping(FunctionName="shop-worker", EventSourceArn=q_arn, BatchSize=10,
    MaximumBatchingWindowInSeconds=2, FunctionResponseTypes=["ReportBatchItemFailures"])
api = gw.create_api(Name=f"shop-{stamp}", ProtocolType="HTTP", Target=arns["shop-api"])
json.dump({"api": api["ApiId"], "endpoint": api.get("ApiEndpoint"), "orders_table": orders_table, "queue": q, "dlq": dlq,
           "esm": esm["UUID"]}, open(STATE, "w"))
print("api", api["ApiId"], api.get("ApiEndpoint"))
