#[cfg(test)]
mod tests {
    use crate::modules::db_manager::{inspect_database_config_web, parse_properties_lowercased};
    use crate::modules::editor::{
        extract_exe_from_shell_command, resolve_preferred_text_editor_from_candidates,
    };
    use crate::modules::web_config::{
        derive_eclipse_tomcat_runtime_name, extract_web_xml_property_dir, inspect_web_project,
        run_web_auto_config, WebAutoConfigRequest,
    };
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("{}_{}_{}", prefix, std::process::id(), nanos))
    }

    #[test]
    fn test_web_project_inspect_returns_expected_paths_when_missing() {
        let proj = unique_temp_dir("wh_missing");
        fs::create_dir_all(&proj).unwrap();

        let insp = inspect_web_project(&proj.to_string_lossy());
        assert!(insp.is_valid_directory);
        assert!(!insp.database_properties.found);
        assert!(!insp.ssoclient_properties.found);
        assert!(!insp.stcliblog4j_properties.found);
        assert!(!insp.web_xml.found);
        assert!(!insp.propertie_location.found);
        assert!(!insp.classpath_file.found);

        assert!(insp
            .database_properties
            .expected_path
            .ends_with("\\WebContent\\WEB-INF\\properties\\database.properties"));
        assert!(insp
            .ssoclient_properties
            .expected_path
            .ends_with("\\WebContent\\WEB-INF\\properties\\ssoclient.properties"));
        assert!(insp
            .stcliblog4j_properties
            .expected_path
            .ends_with("\\WebContent\\WEB-INF\\properties\\stcliblog4j.properties"));
        assert!(insp
            .web_xml
            .expected_path
            .ends_with("\\WebContent\\WEB-INF\\web.xml"));
        assert!(insp
            .propertie_location
            .expected_path
            .ends_with("\\propertie.location"));
        assert!(insp
            .classpath_file
            .expected_path
            .ends_with("\\.classpath"));

        let _ = fs::remove_dir_all(&proj);
    }

    #[test]
    fn test_run_web_auto_config_updates_all_6_files_and_adds_jars_idempotently() {
        let ws = unique_temp_dir("wh_full");
        let tomcat_dir = ws.join("apache-tomcat-11.0.23");
        fs::create_dir_all(tomcat_dir.join("bin")).unwrap();

        let proj = ws.join("mdw_corepkgshiire-web");
        let props_dir = proj.join("WebContent").join("WEB-INF").join("properties");
        let lib_dir = proj.join("WebContent").join("WEB-INF").join("lib");
        fs::create_dir_all(&props_dir).unwrap();
        fs::create_dir_all(&lib_dir).unwrap();

        // Add sample JARs in WebContent/WEB-INF/lib
        fs::write(lib_dir.join("already-present.jar"), b"jar1").unwrap();
        fs::write(lib_dir.join("mssql-jdbc.jar"), b"jar2").unwrap();
        fs::write(lib_dir.join("stclib-core.jar"), b"jar3").unwrap();

        // 1. database.properties
        fs::write(
            props_dir.join("database.properties"),
            concat!(
                "driver=com.microsoft.sqlserver.jdbc.SQLServerDriver\r\n",
                "url=jdbc:sqlserver://192.168.1.10\\\\OLD_INST;databaseName=OLD_DB\r\n",
                "user=OLD_USER\r\n",
                "pswd=OLD_PWD\r\n",
            ),
        )
        .unwrap();

        // 2. ssoclient.properties
        fs::write(
            props_dir.join("ssoclient.properties"),
            "PortalContextPath=/old-context\r\nPortalDomain=http://old-host:9090\r\n",
        )
        .unwrap();

        // 3. stcliblog4j.properties
        fs::write(
            props_dir.join("stcliblog4j.properties"),
            concat!(
                "log4j.appender.stclibSys.File = C:\\eclipse\\old\\log\\stclibSys.log\r\n",
                "log4j.appender.stclibApp.File = C:\\eclipse\\old\\log\\stclibApp.log\r\n",
                "log4j.appender.stclib.File = C:\\eclipse\\old\\log\\stclib.log\r\n",
                "log4j.appender.batch.File = C:\\eclipse\\old\\log\\batch.log\r\n",
            ),
        )
        .unwrap();

        // 4. web.xml
        fs::write(
            proj.join("WebContent").join("WEB-INF").join("web.xml"),
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n",
                "<web-app>\r\n",
                "  <context-param>\r\n",
                "    <param-name>property-dir</param-name>\r\n",
                "    <param-value>C:/eclipse/old/mdw_corepkgshiire-web/WebContent/WEB-INF/properties</param-value>\r\n",
                "  </context-param>\r\n",
                "</web-app>\r\n",
            ),
        )
        .unwrap();

        // 5. propertie.location
        fs::write(
            proj.join("propertie.location"),
            "C:\\eclipse\\old\\mdw_corepkgshiire-web\\WebContent\\WEB-INF\\properties\r\n",
        )
        .unwrap();

        // 6. .classpath (old Tomcat runtime + only 1 of 3 JARs)
        fs::write(
            proj.join(".classpath"),
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n",
                "<classpath>\r\n",
                "\t<classpathentry kind=\"src\" path=\"src\"/>\r\n",
                "\t<classpathentry kind=\"con\" path=\"org.eclipse.jst.server.core.container/org.eclipse.jst.server.tomcat.runtimeTarget/Apache Tomcat v8.5\"/>\r\n",
                "\t<classpathentry kind=\"lib\" path=\"WebContent/WEB-INF/lib/already-present.jar\"/>\r\n",
                "\t<classpathentry kind=\"output\" path=\"WebContent/WEB-INF/classes\"/>\r\n",
                "</classpath>\r\n",
            ),
        )
        .unwrap();

        let insp_before = inspect_web_project(&proj.to_string_lossy());
        assert!(insp_before.database_properties.needs_fix);
        assert!(insp_before.ssoclient_properties.needs_fix);
        assert!(insp_before.stcliblog4j_properties.needs_fix);
        assert!(insp_before.web_xml.needs_fix);
        assert!(insp_before.propertie_location.needs_fix);
        assert!(insp_before.classpath_file.needs_fix);
        assert_eq!(insp_before.web_lib_jar_count, 3);
        assert_eq!(insp_before.missing_lib_jars.len(), 2);

        let res = run_web_auto_config(WebAutoConfigRequest {
            project_path: proj.to_string_lossy().to_string(),
            db_host: Some("10.51.162.54\\YSZY_UT".to_string()),
            db_name: Some("UT_013".to_string()),
            db_user: Some("UT_013".to_string()),
            db_password: Some("UT_013".to_string()),
            portal_context_path: Some("/mdw_corepkgshiire-web".to_string()),
            portal_domain: Some("http://localhost:8080".to_string()),
            tomcat_root: Some(tomcat_dir.to_string_lossy().to_string()),
            tomcat_runtime_name: Some("Apache Tomcat v11.0".to_string()),
            property_dir: None,
        })
        .unwrap();

        assert!(res.success);
        assert_eq!(res.updated_files.len(), 6, "Expected all 6 files updated: {:?}", res.updated_files);

        // Verify DB inspection reads updated values cleanly
        let db_info = inspect_database_config_web(&proj.to_string_lossy());
        assert!(db_info.found);
        assert_eq!(db_info.effective_server.as_deref(), Some("10.51.162.54\\YSZY_UT"));
        assert_eq!(db_info.database.as_deref(), Some("UT_013"));
        assert_eq!(db_info.user.as_deref(), Some("UT_013"));
        assert_eq!(db_info.password.as_deref(), Some("UT_013"));

        // Verify ssoclient.properties
        let sso_map = parse_properties_lowercased(&props_dir.join("ssoclient.properties"));
        assert_eq!(sso_map.get("portalcontextpath").map(String::as_str), Some("/mdw_corepkgshiire-web"));
        assert_eq!(sso_map.get("portaldomain").map(String::as_str), Some("http://localhost:8080"));

        // Verify stcliblog4j.properties uses forward slash local /log/ paths
        let log4j_txt = fs::read_to_string(props_dir.join("stcliblog4j.properties")).unwrap();
        let proj_slash = insp_before.project_path.replace('\\', "/");
        for fname in ["stclibSys.log", "stclibApp.log", "stclib.log", "batch.log"] {
            assert!(
                log4j_txt.contains(&format!("{}/log/{}", proj_slash, fname)),
                "log4j missing {}/log/{}\n{}",
                proj_slash,
                fname,
                log4j_txt
            );
        }

        // Verify web.xml property-dir
        let prop_dir = extract_web_xml_property_dir(&proj.join("WebContent").join("WEB-INF").join("web.xml")).unwrap();
        assert_eq!(prop_dir, format!("{}/WebContent/WEB-INF/properties", proj_slash));

        // Verify propertie.location
        let proploc_txt = fs::read_to_string(proj.join("propertie.location")).unwrap();
        assert!(proploc_txt.contains("WebContent\\WEB-INF\\properties"));

        // Verify .classpath runtime + all 3 JARs present & NO duplicates
        let cp_txt = fs::read_to_string(proj.join(".classpath")).unwrap();
        assert!(cp_txt.contains("tomcat.runtimeTarget/Apache Tomcat v11.0"));
        assert_eq!(cp_txt.matches("already-present.jar").count(), 1);
        assert_eq!(cp_txt.matches("mssql-jdbc.jar").count(), 1);
        assert_eq!(cp_txt.matches("stclib-core.jar").count(), 1);

        // Second Auto Config run must be idempotent (0 updates)
        let res2 = run_web_auto_config(WebAutoConfigRequest {
            project_path: proj.to_string_lossy().to_string(),
            db_host: Some("10.51.162.54\\YSZY_UT".to_string()),
            db_name: Some("UT_013".to_string()),
            db_user: Some("UT_013".to_string()),
            db_password: Some("UT_013".to_string()),
            portal_context_path: Some("/mdw_corepkgshiire-web".to_string()),
            portal_domain: Some("http://localhost:8080".to_string()),
            tomcat_root: Some(tomcat_dir.to_string_lossy().to_string()),
            tomcat_runtime_name: Some("Apache Tomcat v11.0".to_string()),
            property_dir: None,
        })
        .unwrap();
        assert!(res2.updated_files.is_empty(), "Second run should have 0 updates: {:?}", res2.updated_files);

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn test_editor_priority_sakura_npp_notepad_and_tomcat_runtime() {
        let dir = unique_temp_dir("wh_ed");
        fs::create_dir_all(&dir).unwrap();
        let sakura = dir.join("sakura.exe");
        let npp = dir.join("notepad++.exe");
        let notepad = dir.join("notepad.exe");
        fs::write(&sakura, b"x").unwrap();
        fs::write(&npp, b"x").unwrap();
        fs::write(&notepad, b"x").unwrap();

        assert_eq!(
            resolve_preferred_text_editor_from_candidates(
                std::slice::from_ref(&sakura),
                std::slice::from_ref(&npp),
                std::slice::from_ref(&notepad)
            ),
            sakura.to_string_lossy()
        );
        fs::remove_file(&sakura).unwrap();
        assert_eq!(
            resolve_preferred_text_editor_from_candidates(
                std::slice::from_ref(&sakura),
                std::slice::from_ref(&npp),
                std::slice::from_ref(&notepad)
            ),
            npp.to_string_lossy()
        );
        fs::remove_file(&npp).unwrap();
        assert_eq!(
            resolve_preferred_text_editor_from_candidates(&[sakura], &[npp], &[notepad]),
            dir.join("notepad.exe").to_string_lossy()
        );
        assert_eq!(
            extract_exe_from_shell_command("\"C:\\Program Files (x86)\\sakura\\sakura.exe\" \"%1\"").as_deref(),
            Some("C:\\Program Files (x86)\\sakura\\sakura.exe")
        );
        assert_eq!(
            derive_eclipse_tomcat_runtime_name(Some("C:/Users/demo/apache-tomcat-11.0.23")),
            "Apache Tomcat v11.0"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
