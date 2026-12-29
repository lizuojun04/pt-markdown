# 晨光观测 · Field notebook

## 采集

每隔 **5 分钟** 采样。记录 *天气* 和 ~~噪声~~，单位为 `lux`。==复核时间==

### 核对

> [!NOTE]
> 如云层遮挡太阳，请单独记下时间。
>
> - 湖边
> - 林间

#### 统计

| 位置 | 时间 | 结果 |
| :--- | :--: | ---: |
| **湖边** | 06:12 | 150.0 |
| 林间 | 06:14 | 82.5 |

##### 代码

~~~python
samples = [128, 155, 167]
print(sum(samples) / len(samples))
~~~

~~~bash
printf "%s\n" 'ok'
~~~

###### 来源

- [x] [本地记录](/lab/notes/measure.md#L2)
- [ ] [链接](https://example.org/doc)
  - 子项和 <kbd>Esc</kbd>
  - 中文 **标点（示例）** 的边界

最后一段。[^note]

[^note]: 复查原文。
