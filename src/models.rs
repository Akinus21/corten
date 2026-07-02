use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct FileTag {
    pub id: i64,
    pub file_path: String,
    pub tag_id: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    // ============================================================
    // TAG SERIALIZATION/DESERIALIZATION TESTS
    // ============================================================

    #[test]
    fn test_tag_serialize_json() {
        let tag = Tag {
            id: 1,
            name: "work".to_string(),
            description: "Work related files".to_string(),
        };

        let json = serde_json::to_string(&tag).unwrap();
        assert!(json.contains("\"id\":1"));
        assert!(json.contains("\"name\":\"work\""));
        assert!(json.contains("\"description\":\"Work related files\""));
    }

    #[test]
    fn test_tag_deserialize_json() {
        let json = r#"{"id":42,"name":"personal","description":"Personal items"}"#;

        let tag: Tag = serde_json::from_str(json).unwrap();

        assert_eq!(tag.id, 42);
        assert_eq!(tag.name, "personal");
        assert_eq!(tag.description, "Personal items");
    }

    #[test]
    fn test_tag_roundtrip_json() {
        let original = Tag {
            id: 99,
            name: "important".to_string(),
            description: "Important documents".to_string(),
        };

        let json = serde_json::to_string(&original).unwrap();
        let deserialized: Tag = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.id, original.id);
        assert_eq!(deserialized.name, original.name);
        assert_eq!(deserialized.description, original.description);
    }

    #[test]
    fn test_tag_clone() {
        let tag = Tag {
            id: 1,
            name: "work".to_string(),
            description: "Work".to_string(),
        };

        let cloned = tag.clone();

        assert_eq!(cloned.id, tag.id);
        assert_eq!(cloned.name, tag.name);
        assert_eq!(cloned.description, tag.description);
    }

    #[test]
    fn test_tag_debug() {
        let tag = Tag {
            id: 1,
            name: "test".to_string(),
            description: "Test tag".to_string(),
        };

        let debug_str = format!("{:?}", tag);
        assert!(debug_str.contains("Tag"));
        assert!(debug_str.contains("test"));
    }

    // ============================================================
    // FILE_TAG SERIALIZATION/DESERIALIZATION TESTS
    // ============================================================

    #[test]
    fn test_file_tag_serialize_json() {
        let file_tag = FileTag {
            id: 1,
            file_path: "/path/to/file.txt".to_string(),
            tag_id: 5,
        };

        let json = serde_json::to_string(&file_tag).unwrap();
        assert!(json.contains("\"id\":1"));
        assert!(json.contains("\"file_path\":\"/path/to/file.txt\""));
        assert!(json.contains("\"tag_id\":5"));
    }

    #[test]
    fn test_file_tag_deserialize_json() {
        let json = r#"{"id":10,"file_path":"/home/user/doc.pdf","tag_id":3}"#;

        let file_tag: FileTag = serde_json::from_str(json).unwrap();

        assert_eq!(file_tag.id, 10);
        assert_eq!(file_tag.file_path, "/home/user/doc.pdf");
        assert_eq!(file_tag.tag_id, 3);
    }

    #[test]
    fn test_file_tag_roundtrip_json() {
        let original = FileTag {
            id: 42,
            file_path: "/var/log/system.log".to_string(),
            tag_id: 7,
        };

        let json = serde_json::to_string(&original).unwrap();
        let deserialized: FileTag = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.id, original.id);
        assert_eq!(deserialized.file_path, original.file_path);
        assert_eq!(deserialized.tag_id, original.tag_id);
    }

    #[test]
    fn test_file_tag_clone() {
        let file_tag = FileTag {
            id: 1,
            file_path: "/path/file.txt".to_string(),
            tag_id: 2,
        };

        let cloned = file_tag.clone();

        assert_eq!(cloned.id, file_tag.id);
        assert_eq!(cloned.file_path, file_tag.file_path);
        assert_eq!(cloned.tag_id, file_tag.tag_id);
    }

    #[test]
    fn test_file_tag_debug() {
        let file_tag = FileTag {
            id: 1,
            file_path: "/path/file.txt".to_string(),
            tag_id: 2,
        };

        let debug_str = format!("{:?}", file_tag);
        assert!(debug_str.contains("FileTag"));
        assert!(debug_str.contains("/path/file.txt"));
    }

    // ============================================================
    // EDGE CASES
    // ============================================================

    #[test]
    fn test_tag_empty_strings() {
        let tag = Tag {
            id: 0,
            name: "".to_string(),
            description: "".to_string(),
        };

        let json = serde_json::to_string(&tag).unwrap();
        let deserialized: Tag = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.name, "");
        assert_eq!(deserialized.description, "");
    }

    #[test]
    fn test_file_tag_special_characters_in_path() {
        let file_tag = FileTag {
            id: 1,
            file_path: "/path/with spaces/file (1).txt".to_string(),
            tag_id: 2,
        };

        let json = serde_json::to_string(&file_tag).unwrap();
        let deserialized: FileTag = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.file_path, "/path/with spaces/file (1).txt");
    }

    #[test]
    fn test_tag_unicode() {
        let tag = Tag {
            id: 1,
            name: "日本語タグ".to_string(),
            description: "Unicode description: café, naïve".to_string(),
        };

        let json = serde_json::to_string(&tag).unwrap();
        let deserialized: Tag = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.name, "日本語タグ");
        assert!(deserialized.description.contains("café"));
    }
}
