Code with Chinese.

```swift
// 读取配置文件
func load(path: String) -> Config {
    // 如果文件不存在,返回默认值
    guard exists(path) else {
        return .default
    }
    let 名称 = "示例项目"
    print("正在加载:\(名称)")
    return parse(path)
}
```

Text below.
