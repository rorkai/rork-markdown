Code with emoji.

```python
def status(ok):
    # 🎉 every check passed
    print("✅ Build finished")
    print("❌ Tests failed" if not ok else "")
    flags = {"en": "🇬🇧", "ja": "🇯🇵"}
    team = ["👩‍💻", "👨‍🔬"]
    return flags, team
```

Text below.
