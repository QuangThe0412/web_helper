#[cfg(test)]
mod tests {
    use crate::modules::ant_builder::detect_ant_env;
    use crate::modules::db_manager::{inspect_database_config_web, parse_properties_lowercased};
    use crate::modules::editor::{
        extract_exe_from_shell_command, resolve_preferred_text_editor_from_candidates,
    };
    use crate::modules::tomcat_manager::{
        activate_tomcat_users, apply_public_ip_with_value, inspect_tomcat_config,
        parse_firewall_allow_rule_for_port, parse_netstat_listening_for_port,
        parse_portproxy_output, parse_tomcat_shutdown_config, preview_public_ip,
    };
    use crate::modules::web_config::{
        derive_eclipse_tomcat_runtime_name, detect_git_branch, detect_java_env,
        extract_web_xml_property_dir, inspect_web_project, run_web_auto_config,
        WebAutoConfigRequest,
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
            log_dir: None,
            property_dir: None,
            propertie_location_dir: None,
            sync_web_lib_jars: Some(true),
            target_key: None,
            java_source_host: None,
            auto_compile: None,
        })
        .unwrap();

        assert!(res.success);
        assert_eq!(res.updated_files.len(), 7, "Expected all 6 files + Tomcat Context updated: {:?}", res.updated_files);

        // Verify DB inspection reads updated values cleanly
        let db_info = inspect_database_config_web(&proj.to_string_lossy());
        assert!(db_info.found);
        assert_eq!(db_info.effective_server.as_deref(), Some("10.51.162.54\\YSZY_UT"));
        assert_eq!(db_info.database.as_deref(), Some("UT_013"));
        assert_eq!(db_info.user.as_deref(), Some("UT_013"));
        assert_eq!(db_info.password.as_deref(), Some("UT_013"));

        // Verify ssoclient.properties
        let sso_map = parse_properties_lowercased(&props_dir.join("ssoclient.properties"));
        assert_eq!(sso_map.get("portalcontextpath").map(String::as_str), Some("/old-context"));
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
            log_dir: None,
            property_dir: None,
            propertie_location_dir: None,
            sync_web_lib_jars: Some(true),
            target_key: None,
            java_source_host: None,
            auto_compile: None,
        })
        .unwrap();
        assert!(res2.updated_files.is_empty(), "Second run should have 0 updates: {:?}", res2.updated_files);

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn test_classpath_not_forced_for_web_lib_jars_and_stclib_app_log_detected() {
        let ws = unique_temp_dir("wh_optin");
        let tomcat_dir = ws.join("apache-tomcat-11.0.23");
        fs::create_dir_all(tomcat_dir.join("bin")).unwrap();

        let proj = ws.join("sample-web");
        let props_dir = proj.join("WebContent").join("WEB-INF").join("properties");
        let lib_dir = proj.join("WebContent").join("WEB-INF").join("lib");
        let log_dir = proj.join("log");
        fs::create_dir_all(&props_dir).unwrap();
        fs::create_dir_all(&lib_dir).unwrap();
        fs::create_dir_all(&log_dir).unwrap();

        fs::write(lib_dir.join("extra1.jar"), b"j1").unwrap();
        fs::write(lib_dir.join("extra2.jar"), b"j2").unwrap();
        fs::write(log_dir.join("stclibApp.log"), b"INFO app started\n").unwrap();
        fs::write(
            props_dir.join("stcliblog4j.properties"),
            format!(
                "log4j.appender.APP.File = {}/log/stclibApp.log\r\n",
                proj.to_string_lossy().replace('\\', "/")
            ),
        )
        .unwrap();
        fs::write(
            proj.join(".classpath"),
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n",
                "<classpath>\r\n",
                "\t<classpathentry kind=\"con\" path=\"org.eclipse.jst.server.core.container/org.eclipse.jst.server.tomcat.runtimeTarget/Apache Tomcat v11.0\"/>\r\n",
                "\t<classpathentry kind=\"con\" path=\"org.eclipse.jst.j2ee.internal.web.container\"/>\r\n",
                "</classpath>\r\n",
            ),
        )
        .unwrap();

        let insp = inspect_web_project(&proj.to_string_lossy());
        assert!(insp.has_web_app_container);
        assert_eq!(insp.web_lib_jar_count, 2);
        assert!(
            !insp.classpath_file.needs_fix,
            ".classpath should not need fix just because WEB-INF/lib has jars"
        );
        assert!(insp.stclib_app_log.found);
        assert!(insp
            .stclib_app_log
            .path
            .as_deref()
            .unwrap_or("")
            .ends_with("stclibApp.log"));

        let res = run_web_auto_config(WebAutoConfigRequest {
            project_path: proj.to_string_lossy().to_string(),
            tomcat_root: Some(tomcat_dir.to_string_lossy().to_string()),
            tomcat_runtime_name: Some("Apache Tomcat v11.0".to_string()),
            sync_web_lib_jars: Some(false),
            ..Default::default()
        })
        .unwrap();
        assert!(!res.updated_files.contains(&".classpath".to_string()));
        let cp_txt = fs::read_to_string(proj.join(".classpath")).unwrap();
        assert!(!cp_txt.contains("extra1.jar"));

        let java_env = detect_java_env(Some(&proj.to_string_lossy()));
        assert!(!java_env.summary_label.is_empty());

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn test_tomcat_inspection_users_roles_url_context_and_sso_rule() {
        let ws = unique_temp_dir("wh_tc_insp");
        let tc = ws.join("apache-tomcat-11.0.23");
        let conf = tc.join("conf");
        let cat_host = conf.join("Catalina").join("localhost");
        fs::create_dir_all(&cat_host).unwrap();
        fs::create_dir_all(tc.join("bin")).unwrap();

        let proj = ws.join("my-web-app");
        let props = proj.join("WebContent").join("WEB-INF").join("properties");
        fs::create_dir_all(&props).unwrap();

        fs::write(
            conf.join("server.xml"),
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
                "<Server port=\"8005\">\n",
                "  <Service name=\"Catalina\">\n",
                "    <!-- <Connector port=\"9999\" protocol=\"HTTP/1.1\"/> -->\n",
                "    <Connector port=\"8081\" protocol=\"HTTP/1.1\" redirectPort=\"8443\" />\n",
                "    <Engine name=\"Catalina\" defaultHost=\"localhost\">\n",
                "      <Host name=\"localhost\" appBase=\"webapps\" />\n",
                "    </Engine>\n",
                "  </Service>\n",
                "</Server>\n",
            ),
        )
        .unwrap();

        // Commented-only tomcat-users.xml with <must-be-changed> placeholder
        fs::write(
            conf.join("tomcat-users.xml"),
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
                "<tomcat-users>\n",
                "<!--\n",
                "  <role rolename=\"manager-gui\"/>\n",
                "  <role rolename=\"admin-gui\"/>\n",
                "  <user username=\"devadmin\" password=\"<must-be-changed>\" roles=\"manager-gui, admin-gui\"/>\n",
                "-->\n",
                "</tomcat-users>\n",
            ),
        )
        .unwrap();

        fs::write(
            cat_host.join("my-web-app.xml"),
            format!(
                "<Context docBase=\"{}\" reloadable=\"true\"/>\n",
                proj.join("WebContent").to_string_lossy()
            ),
        )
        .unwrap();

        // Case 1: ssoclient.properties uses different IP -> MISMATCH
        fs::write(
            props.join("ssoclient.properties"),
            "PortalContextPath=/my-web-app\r\nPortalDomain=http://10.51.162.99:8080\r\n",
        )
        .unwrap();

        let tc_before =
            inspect_tomcat_config(Some(&tc.to_string_lossy()), Some(&proj.to_string_lossy()));
        assert!(tc_before.valid_tomcat_dir);
        assert_eq!(tc_before.http_protocol.as_deref(), Some("HTTP/1.1"));
        assert_eq!(tc_before.http_port.as_deref(), Some("8081"));
        assert_eq!(tc_before.https_redirect_port.as_deref(), Some("8443"));
        assert_eq!(tc_before.host_name, "localhost");
        assert_eq!(
            tc_before.configured_url.as_deref(),
            Some("http://localhost:8081")
        );
        assert_eq!(
            tc_before.manager_url.as_deref(),
            Some("http://localhost:8081/manager/html")
        );
        assert_eq!(
            tc_before.host_manager_url.as_deref(),
            Some("http://localhost:8081/host-manager/html")
        );
        assert!(tc_before.users.is_empty());
        assert!(tc_before.roles.is_empty());
        assert!(tc_before.has_commented_users_or_roles);
        assert!(tc_before.project_loaded_in_context);
        assert!(!tc_before.sso_mapping_ok);
        assert_eq!(tc_before.sso_mapping_status, "MISMATCH");

        // inspect_web_project must flag ssoclient_properties due to IP/Host mismatch
        let web_insp = inspect_web_project(&proj.to_string_lossy());
        assert!(web_insp.ssoclient_properties.needs_fix);
        assert!(web_insp
            .ssoclient_properties
            .detail
            .contains("Tomcat SSO rule"));

        // Case 2: Activate commented users & roles
        let act_msg = activate_tomcat_users(&tc.to_string_lossy()).unwrap();
        assert!(act_msg.contains("Activated"));
        let tc_after_act =
            inspect_tomcat_config(Some(&tc.to_string_lossy()), Some(&proj.to_string_lossy()));
        assert_eq!(tc_after_act.users.len(), 1);
        assert_eq!(tc_after_act.users[0].username, "devadmin");
        assert_eq!(tc_after_act.users[0].password, "tomcat");
        assert_eq!(
            tc_after_act.roles,
            vec!["manager-gui".to_string(), "admin-gui".to_string()]
        );

        // Case 3: IP-only SSO rule -> localhost matches localhost regardless of port
        fs::write(
            props.join("ssoclient.properties"),
            "PortalContextPath=/my-web-app\r\nPortalDomain=http://localhost:8080\r\n",
        )
        .unwrap();
        let tc_ok =
            inspect_tomcat_config(Some(&tc.to_string_lossy()), Some(&proj.to_string_lossy()));
        assert!(tc_ok.sso_mapping_ok);
        assert_eq!(tc_ok.sso_mapping_status, "OK");

        // Case 3b: Preview Public IP shows old Host/URL & old SSO IP/Domain + port status
        let prev =
            preview_public_ip(Some(&proj.to_string_lossy()), Some(&tc.to_string_lossy())).unwrap();
        assert_eq!(prev.tomcat_old_host, "localhost");
        assert_eq!(prev.tomcat_old_url, "http://localhost:8081");
        assert_eq!(prev.sso_old_ip.as_deref(), Some("localhost"));
        assert_eq!(prev.sso_old_domain.as_deref(), Some("http://localhost:8080"));
        assert!(prev.available_ips.contains(&"localhost".to_string()));
        assert!(!prev.interfaces.is_empty());
        assert_eq!(prev.port_status.port, 8081);

        let (binds, ext) = parse_netstat_listening_for_port(
            "  TCP    0.0.0.0:8080           0.0.0.0:0              LISTENING       1234\r\n  TCP    127.0.0.1:8081         0.0.0.0:0              LISTENING       5678\r\n",
            8080,
        );
        assert_eq!(binds, vec!["0.0.0.0".to_string()]);
        assert!(ext);
        let (binds_local, ext_local) = parse_netstat_listening_for_port(
            "  TCP    127.0.0.1:8081         0.0.0.0:0              LISTENING       5678\r\n",
            8081,
        );
        assert_eq!(binds_local, vec!["127.0.0.1".to_string()]);
        assert!(!ext_local);

        let pf_rules = parse_portproxy_output(
            "Listen on ipv4: Connect to ipv4:\nAddress Port Address Port\n0.0.0.0 1435 172.16.0.196 1435\n",
        );
        assert_eq!(pf_rules.len(), 1);
        assert_eq!(pf_rules[0].listen_port, "1435");
        assert_eq!(pf_rules[0].connect_address, "172.16.0.196");

        let en_fw = concat!(
            "Rule Name:                            Microsoft Teams\n",
            "----------------------------------------------------------------------\n",
            "Enabled:                              Yes\n",
            "Direction:                            In\n",
            "Protocol:                             TCP\n",
            "LocalPort:                            Any\n",
            "Action:                               Allow\n\n",
            "Rule Name:                            Disabled Port 8080\n",
            "Enabled:                              No\n",
            "Direction:                            In\n",
            "Protocol:                             TCP\n",
            "LocalPort:                            8080\n",
            "Action:                               Allow\n\n",
            "Rule Name:                            Blocked Port 8080\n",
            "Enabled:                              Yes\n",
            "Direction:                            In\n",
            "Protocol:                             TCP\n",
            "LocalPort:                            8080\n",
            "Action:                               Block\n\n",
            "Rule Name:                            Custom Tomcat 8080-8085\n",
            "Enabled:                              Yes\n",
            "Direction:                            In\n",
            "Protocol:                             TCP\n",
            "LocalPort:                            8000,8080-8085\n",
            "Action:                               Allow\n"
        );
        assert_eq!(
            parse_firewall_allow_rule_for_port(en_fw, 8080).as_deref(),
            Some("Custom Tomcat 8080-8085")
        );
        assert_eq!(parse_firewall_allow_rule_for_port(en_fw, 9090), None);

        let jp_fw = concat!(
            "\u{898F}\u{5247}\u{540D}:                            Wildcard App\n",
            "\u{6709}\u{52B9}:                              \u{306F}\u{3044}\n",
            "\u{65B9}\u{5411}:                              \u{53D7}\u{4FE1}\n",
            "\u{30D7}\u{30ED}\u{30C8}\u{30B3}\u{30EB}:                        TCP\n",
            "\u{30ED}\u{30FC}\u{30AB}\u{30EB} \u{30DD}\u{30FC}\u{30C8}:                   \u{3059}\u{3079}\u{3066}\n",
            "\u{64CD}\u{4F5C}:                              \u{8A31}\u{53EF}\n\n",
            "\u{898F}\u{5247}\u{540D}:                            JP Tomcat Allow\n",
            "\u{6709}\u{52B9}:                              \u{306F}\u{3044}\n",
            "\u{65B9}\u{5411}:                              \u{53D7}\u{4FE1}\n",
            "\u{30D7}\u{30ED}\u{30C8}\u{30B3}\u{30EB}:                        TCP\n",
            "\u{30ED}\u{30FC}\u{30AB}\u{30EB} \u{30DD}\u{30FC}\u{30C8}:                   8080, 8443\n",
            "\u{64CD}\u{4F5C}:                              \u{8A31}\u{53EF}\n"
        );
        assert_eq!(
            parse_firewall_allow_rule_for_port(jp_fw, 8443).as_deref(),
            Some("JP Tomcat Allow")
        );

        let shutdown_cfg = parse_tomcat_shutdown_config(&tc);
        assert_eq!(shutdown_cfg, Some((8005, "SHUTDOWN".to_string())));

        // Case 4: Apply Public IP -> updates server.xml Host, Catalina/<ip>, and ssoclient.properties
        let pub_res = apply_public_ip_with_value(
            "192.168.0.153",
            Some(&proj.to_string_lossy()),
            Some(&tc.to_string_lossy()),
        )
        .unwrap();
        assert!(pub_res.updated_files.contains(&"server.xml".to_string()));
        assert!(pub_res
            .updated_files
            .contains(&"ssoclient.properties".to_string()));
        assert!(tc
            .join("conf")
            .join("Catalina")
            .join("192.168.0.153")
            .join("my-web-app.xml")
            .is_file());

        let tc_pub =
            inspect_tomcat_config(Some(&tc.to_string_lossy()), Some(&proj.to_string_lossy()));
        assert_eq!(tc_pub.host_name, "192.168.0.153");
        assert_eq!(
            tc_pub.configured_url.as_deref(),
            Some("http://192.168.0.153:8081")
        );
        assert!(tc_pub.sso_mapping_ok);
        assert_eq!(tc_pub.sso_mapping_status, "OK");

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn test_comma_separated_database_properties_inspect_and_auto_config() {
        let proj = unique_temp_dir("wh_csv_db");
        let props = proj.join("WebContent").join("WEB-INF").join("properties");
        fs::create_dir_all(&props).unwrap();

        let db_prop_file = props.join("database.properties");
        fs::write(
            &db_prop_file,
            concat!(
                "database_name,rbsite_ora\r\n",
                "driver,com.microsoft.sqlserver.jdbc.SQLServerDriver\r\n",
                "url,jdbc:sqlserver://172.16.0.233\\MDACT01UT;integratedSecurity=false;databaseName=MDACT026;selectMethod=direct;sendStringParametersAsUnicode=false\r\n",
                "user,sa\r\n",
                "pswd,mdadmin01#\r\n",
            ),
        )
        .unwrap();

        let info = inspect_database_config_web(&proj.to_string_lossy());
        assert!(info.found);
        assert_eq!(info.db_type, "SQL Server");
        assert_eq!(
            info.driver.as_deref(),
            Some("com.microsoft.sqlserver.jdbc.SQLServerDriver")
        );
        assert_eq!(info.database_name_alias.as_deref(), Some("rbsite_ora"));
        assert_eq!(
            info.effective_server.as_deref(),
            Some("172.16.0.233\\MDACT01UT")
        );
        assert_eq!(info.database.as_deref(), Some("MDACT026"));
        assert_eq!(info.user.as_deref(), Some("sa"));
        assert_eq!(info.password.as_deref(), Some("mdadmin01#"));
        assert_eq!(info.summary_label, "MDACT026 (172.16.0.233\\MDACT01UT)");

        let res = run_web_auto_config(WebAutoConfigRequest {
            project_path: proj.to_string_lossy().to_string(),
            db_host: Some("10.51.162.54\\YSZY_UT".to_string()),
            db_name: Some("UT_013".to_string()),
            db_user: Some("UT_013".to_string()),
            db_password: Some("UT_013".to_string()),
            ..Default::default()
        })
        .unwrap();
        assert!(res
            .updated_files
            .contains(&"database.properties".to_string()));

        let updated_txt = fs::read_to_string(&db_prop_file).unwrap();
        assert!(updated_txt.contains("url,jdbc:sqlserver://10.51.162.54\\YSZY_UT;"));
        assert!(updated_txt.contains("databaseName=UT_013"));
        assert!(updated_txt.contains("user,UT_013"));
        assert!(updated_txt.contains("pswd,UT_013"));

        let info2 = inspect_database_config_web(&proj.to_string_lossy());
        assert_eq!(
            info2.effective_server.as_deref(),
            Some("10.51.162.54\\YSZY_UT")
        );
        assert_eq!(info2.database.as_deref(), Some("UT_013"));

        let _ = fs::remove_dir_all(&proj);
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

    #[test]
    fn test_git_branch_ssoclien_csv_and_tomcat_context_dedup() {
        let ws = unique_temp_dir("wh_extra");
        let git_dir = ws.join(".git");
        fs::create_dir_all(&git_dir).unwrap();
        fs::write(git_dir.join("HEAD"), "ref: refs/heads/feature/ui-polish\n").unwrap();

        let proj = ws.join("sample-sso-web");
        let props = proj.join("WebContent").join("WEB-INF").join("properties");
        fs::create_dir_all(&props).unwrap();

        // Test comma-separated ssoclien.properties (fallback spelling)
        let sso_file = props.join("ssoclien.properties");
        fs::write(
            &sso_file,
            "PortalContextPath,/old-ctx\r\nPortalDomain,http://10.0.0.5:9090\r\n",
        )
        .unwrap();

        assert_eq!(
            detect_git_branch(&proj).as_deref(),
            Some("feature/ui-polish")
        );

        let insp = inspect_web_project(&proj.to_string_lossy());
        assert_eq!(insp.git_branch.as_deref(), Some("feature/ui-polish"));
        assert!(insp.ssoclient_properties.found);
        assert!(insp.ssoclient_properties.needs_fix);

        let res = run_web_auto_config(WebAutoConfigRequest {
            project_path: proj.to_string_lossy().to_string(),
            portal_context_path: Some("/sample-sso-web".to_string()),
            portal_domain: Some("http://localhost:8080".to_string()),
            ..Default::default()
        })
        .unwrap();
        assert!(res
            .updated_files
            .contains(&"ssoclient.properties".to_string()));
        let updated_sso = fs::read_to_string(&sso_file).unwrap();
        assert!(updated_sso.contains("PortalContextPath,/old-ctx"));
        assert!(updated_sso.contains("PortalDomain,http://localhost:8080"));
        assert!(!updated_sso.contains("PortalContextPath,/sample-sso-web"));

        // Tomcat contexts: duplicates across Catalina/<host>, Catalina/localhost, webapps dir+.war, and built-in apps
        let tc = ws.join("apache-tomcat-11.0.23");
        let cat_ip = tc.join("conf").join("Catalina").join("192.168.1.10");
        let cat_lh = tc.join("conf").join("Catalina").join("localhost");
        let webapps = tc.join("webapps");
        fs::create_dir_all(&cat_ip).unwrap();
        fs::create_dir_all(&cat_lh).unwrap();
        fs::create_dir_all(tc.join("bin")).unwrap();
        for d in ["ROOT", "docs", "examples", "manager", "host-manager", "sample-sso-web"] {
            fs::create_dir_all(webapps.join(d)).unwrap();
        }
        fs::write(webapps.join("sample-sso-web.war"), b"war").unwrap();
        fs::write(
            tc.join("conf").join("server.xml"),
            "<Server port=\"8005\"><Service name=\"Catalina\"><Connector port=\"8080\" protocol=\"HTTP/1.1\"/><Engine name=\"Catalina\" defaultHost=\"192.168.1.10\"><Host name=\"192.168.1.10\" appBase=\"webapps\"/></Engine></Service></Server>",
        )
        .unwrap();
        let ctx_xml = format!(
            "<Context docBase=\"{}\" path=\"/sample-sso-web\" reloadable=\"true\"/>\n",
            proj.join("WebContent").to_string_lossy()
        );
        fs::write(cat_ip.join("sample-sso-web.xml"), &ctx_xml).unwrap();
        fs::write(cat_lh.join("sample-sso-web.xml"), &ctx_xml).unwrap();
        fs::write(cat_lh.join("manager.xml"), "<Context docBase=\"webapps/manager\"/>\n").unwrap();

        let tc_insp =
            inspect_tomcat_config(Some(&tc.to_string_lossy()), Some(&proj.to_string_lossy()));
        assert_eq!(tc_insp.contexts.len(), 1, "Expected 1 deduplicated context, got: {:?}", tc_insp.contexts);
        assert_eq!(tc_insp.contexts[0].path, "/sample-sso-web");
        assert_eq!(
            tc_insp.contexts[0].source,
            "conf/Catalina/192.168.1.10/sample-sso-web.xml"
        );

        let ant_env = detect_ant_env();
        assert!(!ant_env.short_label.is_empty());

        let _ = fs::remove_dir_all(&ws);
    }
}
