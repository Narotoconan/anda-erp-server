# 接口参数校验示例

以下用虚构的商品目录说明分工。接入真实接口时，沿用该接口的输入语义、权限检查顺序和错误契约。

## HTTP 与 CLI 共用名称规则

示例使用 Rust 2021 和 `serde`、`serde_json`、`validator 0.20`，为 `serde` 和
`validator` 启用 `derive` 特性。HTTP 请求将 JSON 反序列化为 DTO，CLI 参数解析器取得
原始名称。两个入口各自取得输入后，可以通过同一个用例调用 `normalize_name`。

```rust
use serde::Deserialize;
use validator::Validate;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateItemBody {
    name: String,
}

#[derive(Validate)]
struct ItemName<'a> {
    #[validate(length(min = 2, max = 64))]
    value: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
struct InvalidName;

fn normalize_name(raw: &str) -> Result<&str, InvalidName> {
    let name = raw.trim();
    ItemName { value: name }.validate().map_err(|_| InvalidName)?;
    Ok(name)
}

fn main() -> Result<(), serde_json::Error> {
    let body: CreateItemBody = serde_json::from_str(r#"{"name":"  仓储货架  "}"#)?;
    let cli_name = "  仓储货架  ";

    assert_eq!(normalize_name(&body.name), Ok("仓储货架"));
    assert_eq!(normalize_name(cli_name), Ok("仓储货架"));
    assert_eq!(normalize_name("  架  "), Err(InvalidName));
    Ok(())
}
```

字段校验失败后，用例返回可映射到 HTTP 参数错误或 CLI 提示的业务错误。若商品编码要求唯一，
由数据库唯一约束保证并发下的语义，通过用例映射约束冲突。

## PATCH 局部更新

假设商品名称和备注可以分别更新，当前接口约定缺省和 `null` 都表示保留现值。
这样的字段可用 `Option<String>` 表达。以下请求只修改名称。

```json
{
  "name": "  加厚货架  ",
  "remark": null
}
```

假设该用例要求先取得目标并检查编辑权限。授权通过后，只规范化和校验提供了值的字段，
例如用上一节的 `normalize_name` 校验名称。若调整接口语义，让 `null` 表示清空备注，
则需分别表示缺省、显式 `null` 和有值三种状态。

回归测试分别提交缺省字段、`null`、合法值和无效值。将无权操作和无效值组合到同一个请求里，
可以核对接口规定的错误优先级。
