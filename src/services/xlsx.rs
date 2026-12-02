//! XLSX 读取与写出。导入只解析工作簿为文本网格，导出按目标列类型决定单元格类型，
//! 文本列始终以文本单元格写入，超过 Excel 15 位有效数字的小数降级为文本以避免精度丢失。

use calamine::{Data, Reader, Sheets};
use std::io::Cursor;

/// 导出列的单元格类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Numeric,
    Date,
    DateTime,
    Text,
}

/// 由数据库 information_schema 风格的数据类型名推断 Excel 单元格类型。
pub fn kind(type_name: &str) -> Kind {
    let normalized = type_name.trim().to_ascii_lowercase();
    let base = normalized.split(['(', ' ', '[']).next().unwrap_or_default();
    match base {
        "tinyint" | "smallint" | "mediumint" | "int" | "integer" | "bigint" | "serial"
        | "bigserial" | "smallserial" | "int1" | "int2" | "int4" | "int8" | "float" | "float4"
        | "float8" | "real" | "double" | "decimal" | "numeric" | "money" | "smallmoney" | "bit"
        | "year" | "number" | "dec" | "fixed" | "bignum"
        // MySQL 驱动返回的 ColumnType 调试名
        | "tiny" | "short" | "long" | "longlong" | "int24" | "newdecimal" => Kind::Numeric,
        "date" | "newdate" => Kind::Date,
        "time"
        | "timestamp"
        | "datetime"
        | "datetime2"
        | "smalldatetime"
        | "datetimeoffset"
        | "timestamptz"
        | "timestampwithtimezone"
        | "timestampwithouttimezone"
        | "timewithouttimezone"
        | "timewithtimezone" => Kind::DateTime,
        _ => Kind::Text,
    }
}

/// Excel 工作表名规则：去掉非法字符、去空白并截断到 31 个字符。
pub fn normalize_sheet_name(input: &str) -> String {
    let sanitized: String = input
        .chars()
        .map(|ch| match ch {
            '[' | ']' | ':' | '*' | '?' | '/' | '\\' => ' ',
            _ => ch,
        })
        .collect();
    let trimmed = sanitized.trim();
    let base = if trimmed.is_empty() {
        "Sheet1"
    } else {
        trimmed
    };
    base.chars().take(31).collect()
}

/// 去掉无意义的末尾零后统计有效数字位数，超过 15 位时 Excel 数值单元格无法精确表示。
pub fn significant_digits(value: &str) -> usize {
    let trimmed = value.trim();
    let significand = trimmed.split(['e', 'E']).next().unwrap_or(trimmed);
    let (integer, fraction) = significand.split_once('.').unwrap_or((significand, ""));
    integer
        .chars()
        .chain(fraction.trim_end_matches('0').chars())
        .filter(|ch| ch.is_ascii_digit())
        .skip_while(|ch| *ch == '0')
        .count()
}

/// 判断字符串能否作为 Excel 数值单元格写入。
fn excel_number(value: &str) -> Option<f64> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed: f64 = trimmed.parse().ok()?;
    if !parsed.is_finite() || significant_digits(trimmed) > 15 {
        return None;
    }
    Some(parsed)
}

fn cell_text(data: &Data) -> Option<String> {
    match data {
        Data::Empty => None,
        Data::Int(value) => Some(value.to_string()),
        Data::Float(value) => Some(float_text(*value)),
        Data::String(value) => Some(value.clone()),
        Data::Bool(value) => Some(if *value { "true" } else { "false" }.to_string()),
        Data::DateTime(value) => value.as_datetime().map(datetime_text),
        Data::DateTimeIso(value) | Data::DurationIso(value) => Some(value.clone()),
        Data::Error(_) => None,
    }
}

fn float_text(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

fn datetime_text(value: chrono::NaiveDateTime) -> String {
    if value.time() == chrono::NaiveTime::MIN {
        value.format("%Y-%m-%d").to_string()
    } else {
        let text = value.format("%Y-%m-%d %H:%M:%S%.f").to_string();
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn open(data: &[u8]) -> Result<Sheets<Cursor<&[u8]>>, String> {
    calamine::open_workbook_auto_from_rs(Cursor::new(data)).map_err(|error| error.to_string())
}

/// 返回工作簿内全部工作表名称。
pub fn sheet_names(data: &[u8]) -> Result<Vec<String>, String> {
    let workbook = open(data)?;
    Ok(workbook.sheet_names())
}

/// 工作表文本网格，保留绝对行列号用于错误定位。
pub struct Grid {
    /// rows[0] 对应的工作表行号（1 起）。
    pub start_row: usize,
    /// 每行第 0 个单元格对应的工作表列号（1 起）。
    #[allow(dead_code)]
    pub start_column: usize,
    pub rows: Vec<Vec<Option<String>>>,
}

/// 读取整张工作表为文本网格。空单元格为 None，行宽按工作表已用宽度对齐。
pub fn read_sheet(data: &[u8], sheet: &str) -> Result<Grid, String> {
    let mut workbook = open(data)?;
    let range = workbook
        .worksheet_range(sheet)
        .map_err(|error| error.to_string())?;
    let (start_row, start_column) = range.start().unwrap_or((0, 0));
    Ok(Grid {
        start_row: start_row as usize + 1,
        start_column: start_column as usize + 1,
        rows: range
            .rows()
            .map(|row| row.iter().map(cell_text).collect())
            .collect(),
    })
}

/// 将文本网格写出为 XLSX 字节。列类型决定数值/文本单元格，日期列以 ISO 文本写入。
fn write_sheet(
    workbook: &mut rust_xlsxwriter::Workbook,
    sheet_name: &str,
    columns: &[String],
    types: &[String],
    rows: &[Vec<Option<String>>],
    header: bool,
) -> Result<(), String> {
    let worksheet = workbook.add_worksheet();
    worksheet
        .set_name(normalize_sheet_name(sheet_name))
        .map_err(|error| error.to_string())?;
    let mut first_data_row = 0u32;
    if header {
        for (index, column) in columns.iter().enumerate() {
            worksheet
                .write_string(0, index as u16, column.as_str())
                .map_err(|error| error.to_string())?;
        }
        first_data_row = 1;
    }
    for (row_index, row) in rows.iter().enumerate() {
        for (column_index, value) in row.iter().enumerate() {
            if column_index >= columns.len() {
                break;
            }
            let excel_row = first_data_row + row_index as u32;
            let excel_column = column_index as u16;
            let value = value.as_deref();
            let kind = types
                .get(column_index)
                .map(|name| kind(name))
                .unwrap_or(Kind::Text);
            match kind {
                Kind::Numeric => match value.and_then(excel_number) {
                    Some(number) => {
                        worksheet
                            .write_number(excel_row, excel_column, number)
                            .map_err(|error| error.to_string())?;
                    }
                    None => write_text(worksheet, excel_row, excel_column, value)?,
                },
                _ => write_text(worksheet, excel_row, excel_column, value)?,
            }
        }
    }
    Ok(())
}

pub fn write(
    sheet_name: &str,
    columns: &[String],
    types: &[String],
    rows: &[Vec<Option<String>>],
    header: bool,
) -> Result<Vec<u8>, String> {
    use rust_xlsxwriter::Workbook;
    let mut workbook = Workbook::new();
    write_sheet(&mut workbook, sheet_name, columns, types, rows, header)?;
    workbook.save_to_buffer().map_err(|error| error.to_string())
}

/// 大结果集分批写入多个工作表，避免单个表过大。
pub fn write_sheets(
    sheet_name: &str,
    columns: &[String],
    types: &[String],
    chunks: &[&[Vec<Option<String>>]],
    header: bool,
) -> Result<Vec<u8>, String> {
    use rust_xlsxwriter::Workbook;
    let mut workbook = Workbook::new();
    for (index, chunk) in chunks.iter().enumerate() {
        let name = if chunks.len() == 1 {
            normalize_sheet_name(sheet_name)
        } else {
            normalize_sheet_name(&format!("{sheet_name}{}", index + 1))
        };
        write_sheet(&mut workbook, &name, columns, types, chunk, header)?;
    }
    workbook.save_to_buffer().map_err(|error| error.to_string())
}

fn write_text(
    worksheet: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    column: u16,
    value: Option<&str>,
) -> Result<(), String> {
    if let Some(text) = value.filter(|text| !text.is_empty()) {
        worksheet
            .write_string(row, column, text)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workbook(rows: Vec<Vec<Option<&str>>>) -> Vec<u8> {
        let columns = vec!["编号".to_string(), "名称".to_string(), "金额".to_string()];
        let types = vec![
            "varchar".to_string(),
            "text".to_string(),
            "numeric(10,2)".to_string(),
        ];
        let owned: Vec<Vec<Option<String>>> = rows
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|value| value.map(str::to_string))
                    .collect()
            })
            .collect();
        write("导出结果", &columns, &types, &owned, true).expect("write xlsx")
    }

    #[test]
    fn round_trip_keeps_text_and_numbers() {
        let data = workbook(vec![
            vec![Some("00123"), Some("中文列"), Some("12.30")],
            vec![Some("000"), Some("带空格 "), Some("0.3500000")],
            vec![None, None, None],
        ]);
        let sheets = sheet_names(&data).expect("sheet names");
        assert_eq!(sheets, vec!["导出结果".to_string()]);
        let rows = read_sheet(&data, &sheets[0]).expect("read sheet");
        assert_eq!(rows.start_row, 1);
        assert_eq!(rows.start_column, 1);
        assert_eq!(rows.rows.len(), 3);
        assert_eq!(rows.rows[0][0].as_deref(), Some("编号"));
        assert_eq!(rows.rows[1][0].as_deref(), Some("00123"));
        assert_eq!(rows.rows[1][1].as_deref(), Some("中文列"));
        assert_eq!(rows.rows[2][1].as_deref(), Some("带空格 "));
        let mut typed =
            calamine::open_workbook_auto_from_rs(Cursor::new(&data)).expect("reopen xlsx");
        let range = typed.worksheet_range("导出结果").expect("typed range");
        assert!(
            matches!(range.get((1, 2)), Some(Data::Float(_))),
            "{:?}",
            range.get((1, 2))
        );
        assert!(
            matches!(range.get((1, 0)), Some(Data::String(_))),
            "{:?}",
            range.get((1, 0))
        );
    }

    #[test]
    fn large_results_split_into_multiple_sheets() {
        let columns = vec!["编号".to_string()];
        let types = vec!["varchar".to_string()];
        let chunk_a: Vec<Vec<Option<String>>> =
            (0..2).map(|i| vec![Some(format!("a{i}"))]).collect();
        let chunk_b: Vec<Vec<Option<String>>> =
            (0..1).map(|i| vec![Some(format!("b{i}"))]).collect();
        let chunks: Vec<&[Vec<Option<String>>]> = vec![&chunk_a, &chunk_b];
        let data = write_sheets("导出结果", &columns, &types, &chunks, true).expect("write sheets");
        assert_eq!(
            sheet_names(&data).unwrap(),
            vec!["导出结果1".to_string(), "导出结果2".to_string()]
        );
        assert_eq!(read_sheet(&data, "导出结果2").unwrap().rows.len(), 1);
    }

    #[test]
    fn long_numbers_fall_back_to_text_cells() {        assert_eq!(significant_digits("0.3500000"), 2);
        assert_eq!(significant_digits("1234567890123456"), 16);
        assert!(excel_number("1234567890123456").is_none());
        assert_eq!(excel_number("0.3500000"), Some(0.35));
    }

    #[test]
    fn classifies_engine_type_names() {
        assert_eq!(kind("numeric(10,2)"), Kind::Numeric);
        assert_eq!(kind("BIGINT"), Kind::Numeric);
        assert_eq!(kind("datetime2"), Kind::DateTime);
        assert_eq!(kind("timestamp without time zone"), Kind::DateTime);
        assert_eq!(kind("nvarchar(max)"), Kind::Text);
    }

    #[test]
    fn normalizes_sheet_names_like_excel() {
        assert_eq!(normalize_sheet_name("a/b:c*d?e[f]g\\h"), "a b c d e f g h");
        assert_eq!(normalize_sheet_name("   "), "Sheet1");
        assert_eq!(normalize_sheet_name(&"长".repeat(40)).chars().count(), 31);
    }
}
