#!/usr/bin/env python3
"""Refresh the price list of AI models that ships with the server.

  curl -sSo /tmp/prices.json \\
    https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json
  crates/scripts/ai-prices.py /tmp/prices.json > crates/contentera-server/src/ai/prices.json

Prices are US dollars for one million tokens, as decimal text. A model without
a price for its input and output is left out: an unknown price is not zero.
"""
import datetime
import json
import re
import sys
from decimal import Decimal

PROVIDERS = {
    "anthropic": "anthropic",
    "openai": "openai",
    "gemini": "google",
    "xai": "xai",
    "groq": "groq",
    "mistral": "mistral",
    "deepseek": "deepseek",
}
KINDS = {"input": "input_cost_per_token", "cached_input": "cache_read_input_token_cost",
         "cache_write": "cache_creation_input_token_cost", "output": "output_cost_per_token"}


def per_million(entry, key):
    if entry.get(key) is None:
        return None
    amount = (Decimal(str(entry[key])) * 1_000_000).quantize(Decimal("0.000001"))
    whole, _, cents = format(amount, "f").rstrip("0").partition(".")
    return f"{whole or 0}.{cents.ljust(2, '0')}"


def prices(entry, suffix=""):
    return {name: per_million(entry, key + suffix) for name, key in KINDS.items()}


listed = {name: {} for name in sorted(PROVIDERS.values())}
for name, entry in json.load(open(sys.argv[1])).items():
    provider = PROVIDERS.get(entry.get("litellm_provider"))
    if not provider or entry.get("mode") not in ("chat", "responses"):
        continue
    price = prices(entry)
    if price["input"] is None or price["output"] is None:
        continue
    above = None
    for key in entry:
        step = re.fullmatch(r"input_cost_per_token_above_(\d+)k_tokens", key)
        if step:
            above = {"input_tokens": int(step[1]) * 1000, **prices(entry, f"_above_{step[1]}k_tokens")}
            if above["output"] is None:
                above["output"] = price["output"]
    model = {**price, "above": above, "context_tokens": entry.get("max_input_tokens"),
             "max_output_tokens": entry.get("max_output_tokens"),
             "tools": bool(entry.get("supports_function_calling"))}
    model = {k: v for k, v in model.items() if v is not None}
    if above:
        model["above"] = {k: v for k, v in above.items() if v is not None}
    listed[provider][name.split("/", 1)[1] if entry["litellm_provider"] + "/" in name else name] = model

lines = [f' "{p}": {{\n' + ",\n".join(f"  {json.dumps(m)}: {json.dumps(v)}" for m, v in sorted(ms.items())) + "\n }"
         for p, ms in listed.items()]
print(f'{{"as_of": "{datetime.date.today()}", "models": {{\n' + ",\n".join(lines) + "\n}}")
