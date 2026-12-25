"""Tries the sales-report example in Floci (http://localhost:4566): uploads a 156 MB CSV, the
same data gzipped, and a zip with two small CSV files and a 20 MB entry the function skips, then
invokes a 128 MB function with S3 events. Build first:

    cargo lambda build --release -p sales-report   # or the musl target, see the README
    python3 examples/sales-report/floci.py target/lambda/sales-report/bootstrap
"""

import gzip
import io
import json
import os
import sys
import tempfile
import time
import zipfile

import boto3

KW = dict(endpoint_url="http://localhost:4566", region_name="us-east-1",
          aws_access_key_id="test", aws_secret_access_key="test")
SKUS = ["MUG-01", "TEA-07", "BAG-03", "PEN-11"]
ROWS = 12_000_000


def make_files(folder):
    big = os.path.join(folder, "big.csv")
    with open(big, "w") as f:
        f.write("sku,quantity,unit_price\n")
        chunk = []
        for i in range(ROWS):
            chunk.append(f"{SKUS[i % 4]},{i % 5 + 1},{i % 7 + 0.5}\n")
            if len(chunk) == 100_000:
                f.write("".join(chunk))
                chunk = []
        f.write("".join(chunk))
    with open(big, "rb") as src, gzip.open(big + ".gz", "wb") as dst:
        while block := src.read(1 << 20):
            dst.write(block)
    with zipfile.ZipFile(os.path.join(folder, "month.zip"), "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("week1.csv", "sku,quantity,unit_price\nMUG-01,2,12.5\nTEA-07,1,8\n")
        z.writestr("photos/blob.bin", os.urandom(20_000_000), compress_type=zipfile.ZIP_STORED)
        z.writestr("week2.csv", "sku,quantity,unit_price\nBAG-03,3,40\n")
    return [(big, "daily/2026 12 24.csv"), (big + ".gz", "daily/2026-12-24.csv.gz"),
            (os.path.join(folder, "month.zip"), "monthly/december.zip")]


def main(bootstrap):
    s3, lam = boto3.client("s3", **KW), boto3.client("lambda", **KW)
    bucket = f"sales-{int(time.time())}"
    s3.create_bucket(Bucket=bucket)
    with tempfile.TemporaryDirectory() as folder:
        for path, key in make_files(folder):
            s3.upload_file(path, bucket, key)
    code = io.BytesIO()
    with zipfile.ZipFile(code, "w") as z:
        info = zipfile.ZipInfo("bootstrap")
        info.external_attr = 0o755 << 16
        z.writestr(info, open(bootstrap, "rb").read())
    name = "sales-report"
    try:
        lam.delete_function(FunctionName=name)
    except Exception:
        pass
    lam.create_function(FunctionName=name, Runtime="provided.al2023", Handler="bootstrap",
                        Role="arn:aws:iam::000000000000:role/lambda", Code={"ZipFile": code.getvalue()},
                        MemorySize=128, Timeout=300,
                        Environment={"Variables": {"POWERTOOLS_SERVICE_NAME": "sales"}})
    for _ in range(30):
        if lam.get_function(FunctionName=name)["Configuration"].get("State") == "Active":
            break
        time.sleep(1)
    # S3 sends keys URL-encoded, with + for spaces.
    for key in ["daily/2026+12+24.csv", "daily/2026-12-24.csv.gz", "monthly/december.zip"]:
        event = {"Records": [{"s3": {"bucket": {"name": bucket}, "object": {"key": key}}}]}
        started = time.time()
        response = lam.invoke(FunctionName=name, Payload=json.dumps(event).encode())
        out = json.loads(response["Payload"].read())
        if response.get("FunctionError"):
            print(key, "ERROR", out)
            continue
        report = out[0]
        print(f"{key}: {report['bytes']} bytes, {report['rows']} rows, revenue {report['revenue']}, "
              f"peak memory {report['peak_memory_mb']} MB, {time.time() - started:.1f}s")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "target/lambda/sales-report/bootstrap")
