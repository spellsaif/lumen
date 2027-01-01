use lumen::{bytecode::Tier, Completion, Engine};

fn run_all_tiers(source: &str) {
    for tier in [Tier::Interp, Tier::Bytecode, Tier::Jit] {
        let mut engine = Engine::new();
        engine.set_tier(tier);
        engine.set_tier_threshold(0);
        let script = format!(
            r#"
            function eq(a, b, label) {{
                if (a !== b) throw new Error(label + ": expected " + b + ", got " + a);
            }}
            function eqJson(a, b, label) {{
                eq(JSON.stringify(a), JSON.stringify(b), label);
            }}
            {source}
            "ok";
            "#
        );
        match engine.eval(&script, false).unwrap() {
            Completion::Value(v) => assert_eq!(v, "ok", "{tier:?}"),
            Completion::Throw { name, message } => panic!("{tier:?}: {name}: {message}"),
        }
    }
}

#[test]
fn global_match_fast_path_preserves_spec_semantics() {
    run_all_tiers(
        r#"
        // Basic global match and zero-match null return.
        const wordRe = /[a-z]+-[0-9]+/g;
        wordRe.lastIndex = 999;
        eqJson("alpha-1 beta-2 gamma-3".match(wordRe), ["alpha-1", "beta-2", "gamma-3"], "basic");
        eq(wordRe.lastIndex, 0, "lastIndex reset after match");
        eq("no hits here".match(wordRe), null, "zero matches return null");
        eq(wordRe.lastIndex, 0, "lastIndex reset after null match");

        // Direct Symbol.match call.
        wordRe.lastIndex = 42;
        eqJson(wordRe[Symbol.match]("x-9 y-8"), ["x-9", "y-8"], "direct symbol.match");
        eq(wordRe.lastIndex, 0, "lastIndex reset after symbol.match");

        // Empty matches, multiline, sticky+global, and Unicode code-point advancement.
        eqJson("ab".match(/a*/g), ["a", "", ""], "empty matches ascii");
        eqJson("a\nb\nc".match(/^/gm), ["", "", ""], "multiline start anchors");
        eqJson("a😀b".match(/(?:)/gu), ["", "", "", ""], "unicode empty advance");
        eqJson("aaXaa".match(/a/gy), ["a", "a"], "sticky global stops on gap");
        eqJson("a😀b".match(/./gu), ["a", "😀", "b"], "unicode dot");

        // Legacy static RegExp.$& reflects the last match.
        "foo-1 bar-22".match(/[a-z]+-[0-9]+/g);
        eq(RegExp.lastMatch, "bar-22", "legacy lastMatch");

        // Overridden own exec disables shortcut.
        let execCalls = 0;
        const customExec = /a/g;
        customExec.exec = function () {
            execCalls++;
            return execCalls === 1 ? ["CUSTOM"] : null;
        };
        eqJson("aaa".match(customExec), ["CUSTOM"], "own exec override");
        eq(execCalls, 2, "own exec called until null");

        // Non-writable lastIndex throws TypeError.
        const frozen = /a/g;
        Object.defineProperty(frozen, "lastIndex", { value: 0, writable: false });
        let threw = false;
        try { "aa".match(frozen); } catch (e) { threw = e instanceof TypeError; }
        eq(threw, true, "non-writable lastIndex throws");

        // Overridden flags getter on instance disables shortcut.
        const fakeFlags = /a/g;
        let flagsReads = 0;
        Object.defineProperty(fakeFlags, "flags", {
            get() { flagsReads++; return ""; },
        });
        const nonGlobalResult = "ba".match(fakeFlags);
        eq(flagsReads, 1, "instance flags getter observed");
        eqJson(nonGlobalResult, ["a"], "instance flags disables global");

        // Overridden RegExp.prototype.exec disables shortcut.
        const origExec = RegExp.prototype.exec;
        let protoExecCalls = 0;
        RegExp.prototype.exec = function (s) {
            protoExecCalls++;
            return origExec.call(this, s);
        };
        try {
            eqJson("a-1 b-2".match(/[a-z]-[0-9]/g), ["a-1", "b-2"], "proto exec override");
            eq(protoExecCalls, 3, "proto exec observed");
        } finally {
            RegExp.prototype.exec = origExec;
        }

        // Overridden RegExp.prototype[Symbol.match] disables nf_string_match shortcut.
        const origMatch = RegExp.prototype[Symbol.match];
        let symMatchCalls = 0;
        RegExp.prototype[Symbol.match] = function () {
            symMatchCalls++;
            return ["SYM"];
        };
        try {
            eqJson("a-1".match(/[a-z]-[0-9]/g), ["SYM"], "proto symbol.match override");
            eq(symMatchCalls, 1, "proto symbol.match observed");
        } finally {
            RegExp.prototype[Symbol.match] = origMatch;
        }
        "#,
    );
}
