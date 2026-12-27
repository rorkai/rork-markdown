A fence with a language:

```swift
/// Counts the boats in the harbor.
func count(_ boats: [Boat]) -> Int {
	guard !boats.isEmpty else { return 0 }

    let moored = boats.filter { $0.isMoored }
    return moored.count + 12
}
```

A fence without one:

```
one
two

four with a line that goes on for much longer than a phone is wide, so that the card scrolls sideways
```

    An indented block
        with more space

```json
{ "name": "Acme", "boats": 3 }
```

```
```

~~~text
Tildes
~~~

```python
print("The fence does not close")
