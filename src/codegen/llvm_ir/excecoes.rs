use crate::ast;

use super::{EhFase, EhTenteCtx, LlvmGenerator};

/// Estados de `%eh.state` (i32) usados na máquina de estados do codegen:
/// 0 = continuar fluxo normal; 1 = retomar exceção pendente via `resume`;
/// 3 = retorno pendente (valor já armazenado em `%eh.ret`).
const EH_STATE_CONT: i32 = 0;
const EH_STATE_RESUME: i32 = 1;
const EH_STATE_RET: i32 = 3;

impl<'a> LlvmGenerator<'a> {
    /// Indica se algum comando (recursivamente) usa `tente`/`capture`/`falhe`.
    pub(crate) fn comandos_usam_excecao(comandos: &[ast::Comando]) -> bool {
        comandos.iter().any(crate::codegen::comando_usa_excecao)
    }

    /// Landing pad que recebe exceções lançadas no ponto atual da geração.
    fn eh_active_lpad(&self) -> Option<String> {
        let ctx = self.eh_stack.last()?;
        Some(match ctx.phase {
            EhFase::Corpo => ctx.lpad_main.clone(),
            EhFase::Captura => ctx.lpad_cap.clone(),
            EhFase::Finalmente => ctx.lpad_fin.clone(),
        })
    }

    /// Emite os allocas de estado de EH uma vez por função.
    /// Requer `eh_ret_llvm`/`eh_ret_ast` já configurados.
    pub(crate) fn ensure_eh_allocas(&mut self) {
        if self.eh_allocas_done {
            return;
        }
        self.eh_allocas_done = true;
        self.body
            .push_str(&format!("  {} = alloca i32, align 4\n", self.eh_state_slot));
        self.body
            .push_str(&format!("  {} = alloca i32, align 4\n", self.eh_caught_slot));
        self.body.push_str(&format!(
            "  {} = alloca ptr, align 8\n",
            self.eh_resume_ptr_slot
        ));
        self.body.push_str(&format!(
            "  store i32 0, i32* {}\n",
            self.eh_state_slot
        ));
        self.body.push_str(&format!(
            "  store i32 0, i32* {}\n",
            self.eh_caught_slot
        ));
        if !self.eh_ret_llvm.is_empty() && self.eh_ret_llvm != "void" {
            self.body.push_str(&format!(
                "  {} = alloca {}, align 8\n",
                self.eh_ret_slot, self.eh_ret_llvm
            ));
        }
    }

    /// Reinicia o estado de EH ao entrar em uma nova função.
    /// `ret_ast`/`ret_llvm` são o tipo de retorno declarado da função.
    pub(crate) fn begin_function_eh(&mut self, ret_ast: ast::Tipo, ret_llvm: String) {
        self.eh_stack.clear();
        self.capture_stack.clear();
        self.eh_allocas_done = false;
        self.eh_ret_ast = ret_ast;
        self.eh_ret_llvm = ret_llvm;
    }

    /// Emite `call` ou `invoke` para uma função Por do Sol. Quando há um
    /// `tente` ativo, a chamada vira `invoke` apontando para o landing pad
    /// da fase corrente. Retorna o registrador do resultado (não-void).
    pub(crate) fn call_maybe_invoke(
        &mut self,
        ret_ty: &str,
        callee: &str,
        args: &str,
    ) -> Option<String> {
        if let Some(lpad) = self.eh_active_lpad() {
            let ok = self.get_unique_label("inv.ok");
            if ret_ty == "void" {
                self.body.push_str(&format!(
                    "  invoke void {}({}) to label %{} unwind label %{}\n",
                    callee, args, ok, lpad
                ));
            } else {
                let r = self.get_unique_temp_name();
                self.body.push_str(&format!(
                    "  {} = invoke {} {}({}) to label %{} unwind label %{}\n",
                    r, ret_ty, callee, args, ok, lpad
                ));
                self.body.push_str(&format!("{}:\n", ok));
                return Some(r);
            }
            self.body.push_str(&format!("{}:\n", ok));
            return None;
        }
        if ret_ty == "void" {
            self.body
                .push_str(&format!("  call void {}({})\n", callee, args));
        } else {
            let r = self.get_unique_temp_name();
            self.body.push_str(&format!(
                "  {} = call {} {}({})\n",
                r, ret_ty, callee, args
            ));
            return Some(r);
        }
        None
    }

    /// `retorne` com suporte a `tente`/`finalmente`: se houver `tente` cuja
    /// fase ainda não é `finalmente`, agenda retorno pendente (estado 3) e
    /// desvia para o `finally_entry` mais interno; caso contrário emite `ret`.
    pub(crate) fn generate_retorne(&mut self, expr: &Option<ast::Expressao>) {
        if !self.eh_stack.is_empty() {
            if let Some(idx) = self
                .eh_stack
                .iter()
                .rposition(|c| c.phase != EhFase::Finalmente)
            {
                if let Some(e) = expr {
                    let (reg, ty) = self.generate_expressao(e);
                    let ret_ast = self.eh_ret_ast.clone();
                    let coerced = self.ensure_value_type(&reg, &ty, &ret_ast);
                    if !self.eh_ret_llvm.is_empty() && self.eh_ret_llvm != "void" {
                        self.body.push_str(&format!(
                            "  store {} {}, {}* {}\n",
                            self.eh_ret_llvm, coerced, self.eh_ret_llvm, self.eh_ret_slot
                        ));
                    }
                }
                self.body.push_str(&format!(
                    "  store i32 {}, i32* {}\n",
                    EH_STATE_RET, self.eh_state_slot
                ));
                let target = self.eh_stack[idx].finally_entry.clone();
                self.body
                    .push_str(&format!("  br label %{}\n", target));
                return;
            }
        }
        // Sem `tente` pendente: emissão direta.
        if let Some(e) = expr {
            let (reg, tipo) = self.generate_expressao(e);
            let llvm_type = self.map_type_to_llvm_arg(&tipo);
            self.body
                .push_str(&format!("  ret {0} {1}\n", llvm_type, reg));
        } else {
            self.body.push_str("  ret void\n");
        }
    }

    /// `falhe <expr>` / `falhe;` / `falhe e`.
    pub(crate) fn generate_falhe(&mut self, expr_opt: &Option<ast::Expressao>) {
        match expr_opt {
            None => {
                // `falhe;` relança a exceção do capture mais interno.
                match self.capture_stack.last() {
                    Some(&(ctx_idx, _)) => self.emit_rethrow_resume(ctx_idx),
                    None => panic!(
                        "'falhe;' sem exceção capturada ativa requer um 'capture' anterior"
                    ),
                }
            }
            Some(e) => {
                // `falhe e` onde `e` é variável de capture: relança essa exceção.
                if let ast::Expressao::Identificador(nome) = e {
                    if let Some(pos) =
                        self.capture_stack.iter().rposition(|(_, n)| n == nome)
                    {
                        let ctx_idx = self.capture_stack[pos].0;
                        self.emit_rethrow_resume(ctx_idx);
                        return;
                    }
                }
                let (reg, ty) = self.generate_expressao(e);
                match ty {
                    ast::Tipo::Texto | ast::Tipo::Decimal => {
                        self.emit_throw_texto(&reg);
                    }
                    ast::Tipo::Classe(_) | ast::Tipo::Aplicado { .. } => {
                        self.emit_throw_obj_copy(&reg, &ty);
                    }
                    _ => panic!(
                        "'falhe' requer um texto ou uma exceção ('Erro' ou derivado); recebido {:?}",
                        ty
                    ),
                }
            }
        }
    }

    /// Agenda retomada da exceção associada ao `tente` de índice `ctx_idx`
    /// (seu `lpad_slot`) e desvia para o `finally_entry` mais interno ainda
    /// pendente. Se não houver `finally` pendente, emite `resume` direto.
    fn emit_rethrow_resume(&mut self, ctx_idx: usize) {
        let slot = self.eh_stack[ctx_idx].lpad_slot.clone();
        self.body.push_str(&format!(
            "  store ptr {}, ptr {}\n",
            slot, self.eh_resume_ptr_slot
        ));
        self.body.push_str(&format!(
            "  store i32 {}, i32* {}\n",
            EH_STATE_RESUME, self.eh_state_slot
        ));
        if let Some(idx) = self
            .eh_stack
            .iter()
            .rposition(|c| c.phase != EhFase::Finalmente)
        {
            let target = self.eh_stack[idx].finally_entry.clone();
            self.body
                .push_str(&format!("  br label %{}\n", target));
        } else {
            let target = self.eh_stack[ctx_idx].outer_lpad.clone();
            self.emit_resume_pending_to(target.as_deref());
        }
    }

    /// Dado o ponteiro da exceção entregue pelo landing pad (o
    /// `_Unwind_Exception`/`unwindHeader`), retorna o ponteiro do objeto
    /// lançado: `adjustedPtr`, campo imediatamente anterior ao
    /// `unwindHeader` na struct `__cxa_exception` do libc++abi
    /// (`__cxa_begin_catch` retorna exatamente esse valor).
    fn emit_adjusted_exception_obj(&mut self, exn_reg: &str) -> String {
        let slot = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = getelementptr i8, ptr {}, i64 -8\n",
            slot, exn_reg
        ));
        let obj = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = load ptr, ptr {}\n",
            obj, slot
        ));
        obj
    }

    /// Emite a retomada da exceção apontada por `%eh.resume_ptr`.
    /// Com `target` (o landing pad que envolve o `tente` atual), usa
    /// `invoke @porsol_rethrow` com aresta de unwind explícita — um
    /// `resume` aqui poderia ser re-associado pelo LSDA ao landing pad
    /// interno e recapturar a própria exceção. Sem `target`, emite
    /// `resume` para propagar ao chamador.
    fn emit_resume_pending_to(&mut self, target: Option<&str>) {
        let p = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = load ptr, ptr {}\n",
            p, self.eh_resume_ptr_slot
        ));
        let lpv = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = load {{ ptr, i32 }}, {{ ptr, i32 }}* {}\n",
            lpv, p
        ));
        match target {
            Some(lpad) => {
                let hdr = self.get_unique_temp_name();
                self.body.push_str(&format!(
                    "  {} = extractvalue {{ ptr, i32 }} {}, 0\n",
                    hdr, lpv
                ));
                let dead = self.get_unique_label("eh.rethrow.dead");
                self.body.push_str(&format!(
                    "  invoke void @porsol_rethrow(ptr {}) to label %{} unwind label %{}\n",
                    hdr, dead, lpad
                ));
                self.body.push_str(&format!("{}:\n", dead));
                self.body.push_str("  unreachable\n");
            }
            None => {
                self.body
                    .push_str(&format!("  resume {{ ptr, i32 }} {}\n", lpv));
            }
        }
    }

    /// `falhe "texto"`: instancia a classe `Erro` (a classe concreta cujo
    /// nome simples é `Erro`) com o texto como argumento e a lança.
    fn emit_throw_texto(&mut self, texto_reg: &str) {
        let erro_fqn = self
            .type_checker
            .classes
            .keys()
            .filter(|k| k.rsplit('.').next() == Some("Erro"))
            .min_by_key(|k| k.len())
            .cloned()
            .unwrap_or_else(|| "Erro".to_string());
        let class_decl = match self.type_checker.classes.get(&erro_fqn) {
            Some(d) => d,
            None => {
                // Sem classe `Erro` local: instancia Sistema.Erros.Erro
                // da stdlib (handle PorsolObj) com o texto como mensagem.
                if let Some(std_fqn) = self.resolve_stdlib_base("Erro") {
                    let key = self.create_global_string(&std_fqn);
                    let obj = self.get_unique_temp_name();
                    self.body.push_str(&format!(
                        "  {} = call i8* @porsol_obj_new(i8* {})\n",
                        obj, key
                    ));
                    let values = vec![
                        (obj.clone(), ast::Tipo::Objeto),
                        (texto_reg.to_string(), ast::Tipo::Texto),
                    ];
                    self.emit_native_call(
                        "Erro::construtor",
                        &values,
                        &ast::Tipo::Vazio,
                    );
                    self.emit_throw_stdlib_obj(&obj);
                } else {
                    panic!("Classe 'Erro' não encontrada para 'falhe <texto>'");
                }
                return;
            }
        };

        let sanitized = erro_fqn.replace('.', "_");
        let struct_type = format!("%class.{}", sanitized);
        let struct_ptr_type = format!("%class.{}*", sanitized);

        // Aloca via __cxa_allocate_exception (o runtime libera ao tratar).
        let size_reg = self.emit_sizeof_class(&struct_type, &struct_ptr_type);
        let exc = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = call ptr @__cxa_allocate_exception(i64 {})\n",
            exc, size_reg
        ));
        self.body.push_str(&format!(
            "  call void @llvm.memset.p0i8.i64(i8* align 1 {}, i8 0, i64 {}, i1 false)\n",
            exc, size_reg
        ));
        let obj = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = bitcast ptr {} to {}\n",
            obj, exc, struct_ptr_type
        ));
        self.emit_vtable_init(&obj, &struct_ptr_type, &erro_fqn);

        // Construtor compatível com 1 argumento (o texto), com defaults.
        let mut escolhido: Option<&ast::ConstrutorClasse> = None;
        let mut melhor_total = 0usize;
        for ctor in &class_decl.construtores {
            let total = ctor.parametros.len();
            let obrig = ctor
                .parametros
                .iter()
                .filter(|p| p.valor_padrao.is_none())
                .count();
            if obrig <= 1 && total >= 1 && total >= melhor_total {
                melhor_total = total;
                escolhido = Some(ctor);
            }
        }
        if let Some(ctor) = escolhido {
            let mut final_args: Vec<(String, ast::Tipo)> = Vec::new();
            for (idx, param) in ctor.parametros.iter().enumerate() {
                if idx == 0 {
                    final_args.push((texto_reg.to_string(), ast::Tipo::Texto));
                } else if let Some(def_expr) = &param.valor_padrao {
                    final_args.push(self.generate_expressao(def_expr));
                } else {
                    panic!("Construtor de 'Erro' incompatível com 'falhe <texto>'");
                }
            }
            let func_name =
                format!("{0}::construtor${1}", erro_fqn, ctor.parametros.len())
                    .replace('.', "_");
            let mut args_llvm = vec![format!("{} {}", struct_ptr_type, obj)];
            for (reg, ty) in &final_args {
                args_llvm.push(format!("{} {}", self.map_type_to_llvm_arg(ty), reg));
            }
            self.call_maybe_invoke(
                "void",
                &format!("@\"{}\"", func_name),
                &args_llvm.join(", "),
            );
        } else {
            // Sem construtor: tenta gravar o texto no membro 'Mensagem'.
            let (member_ptr, member_type) = self.get_member_ptr(&obj, &erro_fqn, "Mensagem");
            let coerced = self.ensure_value_type(texto_reg, &ast::Tipo::Texto, &member_type);
            let llvm_type = self.map_type_to_llvm_storage(&member_type);
            self.body.push_str(&format!(
                "  store {} {}, {} {}\n",
                llvm_type,
                coerced,
                self.map_type_to_llvm_ptr(&member_type),
                member_ptr
            ));
        }

        self.emit_throw_cxa(&exc);
    }

    /// `falhe <obj>`: copia o objeto para storage de exceção
    /// (`__cxa_allocate_exception`) e o lança. Cópia rasa: campos apontados
    /// são compartilhados.
    fn emit_throw_obj_copy(&mut self, obj_reg: &str, ty: &ast::Tipo) {
        let fqn = match ty {
            ast::Tipo::Classe(n) => self
                .type_checker
                .resolver_nome_classe(n, &self.namespace_path),
            ast::Tipo::Aplicado { nome, args } => {
                let base = self
                    .type_checker
                    .resolver_nome_classe(nome, &self.namespace_path);
                let norm_args: Vec<ast::Tipo> = args
                    .iter()
                    .map(|a| self.resolve_type(a, &self.namespace_path))
                    .collect();
                if norm_args.is_empty() {
                    base
                } else {
                    self.mangle_aplicado_name(&base, &norm_args)
                }
            }
            _ => unreachable!(),
        };
        // Exceções da biblioteca padrão são handles PorsolObj (i8*)
        // gerenciados pelo runtime: copia o objeto para storage de
        // exceção e o lança.
        if self.lib_classe_by_fqn(&fqn).is_some() {
            self.emit_throw_stdlib_obj(obj_reg);
            return;
        }
        let sanitized = fqn.replace('.', "_");
        let struct_type = format!("%class.{}", sanitized);
        let struct_ptr_type = format!("%class.{}*", sanitized);

        let size_reg = self.emit_sizeof_class(&struct_type, &struct_ptr_type);
        let exc = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = call ptr @__cxa_allocate_exception(i64 {})\n",
            exc, size_reg
        ));
        // Cópia rasa do objeto inteiro (vtable + campos).
        let src8 = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = bitcast {} {} to i8*\n",
            src8,
            self.map_type_to_llvm_ptr(ty),
            obj_reg
        ));
        self.body.push_str(&format!(
            "  call void @llvm.memcpy.p0i8.p0i8.i64(i8* align 1 {}, i8* align 1 {}, i64 {}, i1 false)\n",
            exc, src8, size_reg
        ));
        self.emit_throw_cxa(&exc);
    }

    /// Emite `sizeof(%class.X)` como i64 via gep+ptrtoint.
    fn emit_sizeof_class(&mut self, struct_type: &str, struct_ptr_type: &str) -> String {
        let gep = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = getelementptr inbounds {}, {} null, i32 1\n",
            gep, struct_type, struct_ptr_type
        ));
        let size = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = ptrtoint {} {} to i64\n",
            size, struct_ptr_type, gep
        ));
        size
    }

    /// Grava o ponteiro da vtable da classe no primeiro campo do objeto.
    fn emit_vtable_init(&mut self, obj: &str, struct_ptr_type: &str, fqn: &str) {
        if let Some(vt_len) = self.vtables.get(fqn).map(|v| v.len()) {
            let vt_sym = self.vtable_global_symbol(fqn);
            let arr_len = vt_len + 1;
            let vt_elem0 = self.get_unique_temp_name();
            self.body.push_str(&format!(
                "  {} = getelementptr inbounds [{} x i8*], [{} x i8*]* {}, i32 0, i32 0\n",
                vt_elem0, arr_len, arr_len, vt_sym
            ));
            let vptr_ptr = self.get_unique_temp_name();
            self.body.push_str(&format!(
                "  {} = bitcast {} {} to i8***\n",
                vptr_ptr, struct_ptr_type, obj
            ));
            self.body.push_str(&format!(
                "  store i8** {}, i8*** {}\n",
                vt_elem0, vptr_ptr
            ));
        }
    }

    /// Emite `__cxa_throw` (invoke para o landing pad ativo, ou call).
    /// Seguido de `unreachable` e de um novo label para código subsequente.
    fn emit_throw_cxa(&mut self, obj_reg: &str) {
        if let Some(lpad) = self.eh_active_lpad() {
            let ok = self.get_unique_label("throw.ok");
            self.body.push_str(&format!(
                "  invoke void @__cxa_throw(ptr {}, ptr @.porsol_tinfo, ptr null) to label %{} unwind label %{}\n",
                obj_reg, ok, lpad
            ));
            self.body.push_str(&format!("{}:\n", ok));
            self.body.push_str("  unreachable\n");
        } else {
            self.body.push_str(&format!(
                "  call void @__cxa_throw(ptr {}, ptr @.porsol_tinfo, ptr null)\n",
                obj_reg
            ));
            self.body.push_str("  unreachable\n");
        }
        let next = self.get_unique_label("throw.next");
        self.body.push_str(&format!("{}:\n", next));
    }

    /// Codegen de `tente { ... } capture (...) { ... } finalmente { ... }`.
    pub(crate) fn generate_tente(
        &mut self,
        bloco: &[ast::Comando],
        captures: &[ast::CaptureExcecao],
        bloco_finalmente: &Option<Vec<ast::Comando>>,
    ) {
        self.ensure_eh_allocas();
        let ctx_idx = self.eh_stack.len();
        let outer_lpad = self.eh_active_lpad();

        let l_body = self.get_unique_label("eh.body");
        let l_lpad_main = self.get_unique_label("eh.lpad");
        let l_lpad_cap = self.get_unique_label("eh.lpadcap");
        let l_lpad_fin = self.get_unique_label("eh.lpadfin");
        let l_finally = self.get_unique_label("eh.fin");
        let l_after = self.get_unique_label("eh.after");
        let l_cont = self.get_unique_label("eh.cont");
        let l_resume = self.get_unique_label("eh.resume");
        let l_retcheck = self.get_unique_label("eh.retcheck");
        let l_dispatch = self.get_unique_label("eh.disp");
        let l_nomatch = self.get_unique_label("eh.nomatch");

        let lpad_slot = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = alloca {{ ptr, i32 }}, align 8\n",
            lpad_slot
        ));
        let obj_slot = self.get_unique_temp_name();
        self.body.push_str(&format!("  {} = alloca ptr, align 8\n", obj_slot));

        let ctx = EhTenteCtx {
            lpad_main: l_lpad_main.clone(),
            lpad_cap: l_lpad_cap.clone(),
            lpad_fin: l_lpad_fin.clone(),
            finally_entry: l_finally.clone(),
            after_finally: l_after.clone(),
            cont: l_cont.clone(),
            lpad_slot: lpad_slot.clone(),
            outer_lpad,
            phase: EhFase::Corpo,
        };
        self.eh_stack.push(ctx);

        self.body.push_str(&format!("  br label %{}\n", l_body));

        // ---- landing pad principal (exceções no corpo `tente`) ----
        self.body.push_str(&format!("{}:\n", l_lpad_main));
        let lp = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = landingpad {{ ptr, i32 }} catch ptr @.porsol_tinfo\n",
            lp
        ));
        self.body.push_str(&format!(
            "  store {{ ptr, i32 }} {}, {{ ptr, i32 }}* {}\n",
            lp, lpad_slot
        ));
        self.body.push_str(&format!(
            "  store ptr {}, ptr {}\n",
            lpad_slot, self.eh_resume_ptr_slot
        ));
        let exn = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = extractvalue {{ ptr, i32 }} {}, 0\n",
            exn, lp
        ));
        self.body.push_str(&format!(
            "  store ptr {}, ptr {}\n",
            exn, obj_slot
        ));
        if captures.is_empty() {
            // Sem captures: executa `finalmente` e relança via `resume`.
            self.body.push_str(&format!(
                "  store i32 {}, i32* {}\n",
                EH_STATE_RESUME, self.eh_state_slot
            ));
            self.body
                .push_str(&format!("  br label %{}\n", l_finally));
        } else {
            self.body
                .push_str(&format!("  br label %{}\n", l_dispatch));
        }

        // ---- corpo protegido ----
        self.body.push_str(&format!("{}:\n", l_body));
        // Descarta exceção pendente deixada por nativos anteriores a
        // este `tente` (só é consumida dentro de regiões de EH).
        self.body.push_str("  call ptr @porsol_take_exc()\n");
        for cmd in bloco {
            self.generate_comando(cmd);
        }
        self.body
            .push_str(&format!("  br label %{}\n", l_finally));

        // ---- dispatch de captures ----
        if !captures.is_empty() {
            self.body.push_str(&format!("{}:\n", l_dispatch));
            let mut test_labels: Vec<String> = Vec::new();
            let mut cap_labels: Vec<String> = Vec::new();
            for _ in captures {
                test_labels.push(self.get_unique_label("eh.test"));
                cap_labels.push(self.get_unique_label("eh.cap"));
            }
            self.body
                .push_str(&format!("  br label %{}\n", test_labels[0]));

            for (i, captura) in captures.iter().enumerate() {
                // Bloco de teste do capture i. A fase vira Captura aqui para
                // que chamadas no filtro `quando` invoquem o lpad_cap.
                self.eh_stack[ctx_idx].phase = EhFase::Captura;
                self.body.push_str(&format!("{}:\n", test_labels[i]));
                let next_test = if i + 1 < captures.len() {
                    test_labels[i + 1].clone()
                } else {
                    l_nomatch.clone()
                };

                // Ponteiro da exceção: `obj_slot` guarda o unwind header
                // (o que `__cxa_begin_catch` espera); o objeto lançado fica
                // em `unwindHeader - 8` (`adjustedPtr` do __cxa_exception) e
                // é o que o teste de tipo/binding devem usar.
                let mut var_backup: Option<(String, Option<(String, ast::Tipo)>)> = None;
                let mut exn_raw: Option<String> = None;
                let mut obj_adj: Option<String> = None;
                if captura.nome.is_some() || captura.tipo.is_some() {
                    let raw = self.get_unique_temp_name();
                    self.body.push_str(&format!(
                        "  {} = load ptr, ptr {}\n",
                        raw, obj_slot
                    ));
                    obj_adj = Some(self.emit_adjusted_exception_obj(&raw));
                    exn_raw = Some(raw);
                }
                if let Some(nome) = &captura.nome {
                    let slot = self.get_unique_temp_name();
                    let bind_ty = match &captura.tipo {
                        Some(t) => self.resolve_type(t, &self.namespace_path),
                        None => self.resolve_type(
                            &ast::Tipo::Classe("Erro".to_string()),
                            &self.namespace_path,
                        ),
                    };
                    let llvm_ty = self.map_type_to_llvm_storage(&bind_ty);
                    let align = self.get_type_alignment(&bind_ty);
                    self.body.push_str(&format!(
                        "  {} = alloca {}, align {}\n",
                        slot, llvm_ty, align
                    ));
                    let obj = obj_adj.clone().unwrap();
                    self.body.push_str(&format!(
                        "  store {} {}, {}* {}\n",
                        llvm_ty, obj, llvm_ty, slot
                    ));
                    var_backup = Some((nome.clone(), self.variables.get(nome).cloned()));
                    self.variables
                        .insert(nome.clone(), (slot.clone(), bind_ty));
                }

                // Condição de tipo (vtable) + filtro `quando`.
                let mut cond: Option<String> = None;
                if let Some(tipo) = &captura.tipo {
                    let base_fqn = match self.resolve_type(tipo, &self.namespace_path) {
                        ast::Tipo::Classe(n) => self
                            .type_checker
                            .resolver_nome_classe(&n, &self.namespace_path),
                        ast::Tipo::Aplicado { nome, .. } => self
                            .type_checker
                            .resolver_nome_classe(&nome, &self.namespace_path),
                        _ => String::new(),
                    };
                    let obj = obj_adj.clone().unwrap();
                    cond = Some(
                        self.emit_exception_type_test(&obj, &base_fqn)
                            .unwrap_or_else(|| "false".to_string()),
                    );
                }
                if let Some(filtro) = &captura.filtro {
                    let (freg, fty) = self.generate_expressao(filtro);
                    let fbool = self.ensure_bool(&freg, &fty);
                    cond = Some(match cond {
                        Some(prev) => {
                            let both = self.get_unique_temp_name();
                            self.body.push_str(&format!(
                                "  {} = and i1 {}, {}\n",
                                both, prev, fbool
                            ));
                            both
                        }
                        None => fbool,
                    });
                }

                match cond {
                    Some(c) => self.body.push_str(&format!(
                        "  br i1 {}, label %{}, label %{}\n",
                        c, cap_labels[i], next_test
                    )),
                    None => self.body.push_str(&format!(
                        "  br label %{}\n",
                        cap_labels[i]
                    )),
                }

                // Bloco do corpo do capture i.
                self.body.push_str(&format!("{}:\n", cap_labels[i]));
                // begin_catch recebe o unwind header (não o objeto) e
                // retorna o objeto ajustado para a captura.
                let obj = match &exn_raw {
                    Some(o) => o.clone(),
                    None => {
                        let o = self.get_unique_temp_name();
                        self.body.push_str(&format!(
                            "  {} = load ptr, ptr {}\n",
                            o, obj_slot
                        ));
                        o
                    }
                };
                let adj = self.get_unique_temp_name();
                self.body.push_str(&format!(
                    "  {} = call ptr @__cxa_begin_catch(ptr {})\n",
                    adj, obj
                ));
                if let Some(nome) = &captura.nome {
                    if let Some((slot, ty)) = self.variables.get(nome).cloned() {
                        let llvm_ty = self.map_type_to_llvm_storage(&ty);
                        self.body.push_str(&format!(
                            "  store {} {}, {}* {}\n",
                            llvm_ty, adj, llvm_ty, slot
                        ));
                    }
                }
                self.body.push_str(&format!(
                    "  store i32 1, i32* {}\n",
                    self.eh_caught_slot
                ));
                // Nome sentinela para captures sem variável: permite `falhe;`.
                let bind_name = captura
                    .nome
                    .clone()
                    .unwrap_or_else(|| format!("__eh_ex_{}", ctx_idx));
                self.capture_stack.push((ctx_idx, bind_name));
                for cmd in &captura.corpo {
                    self.generate_comando(cmd);
                }
                self.capture_stack.pop();
                self.body.push_str("  call void @__cxa_end_catch()\n");
                self.body.push_str(&format!(
                    "  store i32 0, i32* {}\n",
                    self.eh_caught_slot
                ));
                if let Some((nome, backup)) = var_backup {
                    match backup {
                        Some(v) => {
                            self.variables.insert(nome, v);
                        }
                        None => {
                            self.variables.remove(&nome);
                        }
                    }
                }
                // Capture tratado: estado 0 e segue para `finalmente`/fim.
                self.body.push_str(&format!(
                    "  store i32 {}, i32* {}\n",
                    EH_STATE_CONT, self.eh_state_slot
                ));
                self.body
                    .push_str(&format!("  br label %{}\n", l_finally));
            }

            // Nenhum capture correspondeu: agenda retomada e vai ao finally.
            self.body.push_str(&format!("{}:\n", l_nomatch));
            self.body.push_str(&format!(
                "  store i32 {}, i32* {}\n",
                EH_STATE_RESUME, self.eh_state_slot
            ));
            self.body
                .push_str(&format!("  br label %{}\n", l_finally));
        }

        // ---- landing pad de captures/filtros ----
        if !captures.is_empty() {
            self.body.push_str(&format!("{}:\n", l_lpad_cap));
            self.emit_lpad_resume_tail(&lpad_slot.clone(), &obj_slot, &l_finally);
        }

        // ---- entrada do finally ----
        self.body.push_str(&format!("{}:\n", l_finally));
        self.eh_stack[ctx_idx].phase = EhFase::Finalmente;
        if let Some(finalmente) = bloco_finalmente {
            for cmd in finalmente {
                self.generate_comando(cmd);
            }
        }
        self.body
            .push_str(&format!("  br label %{}\n", l_after));

        // ---- landing pad do finally ----
        if bloco_finalmente.is_some() {
            self.body.push_str(&format!("{}:\n", l_lpad_fin));
            self.emit_lpad_resume_tail(&lpad_slot.clone(), &obj_slot, &l_after);
        }

        // ---- dispatch pós-finally ----
        self.body.push_str(&format!("{}:\n", l_after));
        let st = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = load i32, i32* {}\n",
            st, self.eh_state_slot
        ));
        self.body.push_str(&format!(
            "  switch i32 {}, label %{} [ i32 {}, label %{} i32 {}, label %{} i32 {}, label %{} ]\n",
            st, l_cont, EH_STATE_CONT, l_cont, EH_STATE_RESUME, l_resume, EH_STATE_RET, l_retcheck
        ));

        self.body.push_str(&format!("{}:\n", l_resume));
        let resume_target = self.eh_stack[ctx_idx].outer_lpad.clone();
        self.emit_resume_pending_to(resume_target.as_deref());

        self.body.push_str(&format!("{}:\n", l_retcheck));
        // Propaga o retorno pendente para o `finally` do `tente` pai mais
        // próximo que ainda não executou `finalmente`; senão, `ret` real.
        let parent = self.eh_stack[..self.eh_stack.len() - 1]
            .iter()
            .rposition(|c| c.phase != EhFase::Finalmente)
            .map(|i| self.eh_stack[i].finally_entry.clone());
        match parent {
            Some(target) => {
                self.body
                    .push_str(&format!("  br label %{}\n", target));
            }
            None => {
                if self.eh_ret_llvm.is_empty() || self.eh_ret_llvm == "void" {
                    self.body.push_str("  ret void\n");
                } else {
                    let rv = self.get_unique_temp_name();
                    self.body.push_str(&format!(
                        "  {} = load {}, {}* {}\n",
                        rv, self.eh_ret_llvm, self.eh_ret_llvm, self.eh_ret_slot
                    ));
                    self.body.push_str(&format!(
                        "  ret {} {}\n",
                        self.eh_ret_llvm, rv
                    ));
                }
            }
        }

        self.body.push_str(&format!("{}:\n", l_cont));
        self.eh_stack.pop();
    }

    /// Corpo comum dos landing pads de captura/finally: guarda o novo
    /// landing pad como exceção pendente, encerra um `catch` ativo (se
    /// houver), marca estado RESUME e desvia para `target_label`.
    fn emit_lpad_resume_tail(
        &mut self,
        lpad_slot: &str,
        obj_slot: &str,
        target_label: &str,
    ) {
        let lp = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = landingpad {{ ptr, i32 }} catch ptr @.porsol_tinfo\n",
            lp
        ));
        self.body.push_str(&format!(
            "  store {{ ptr, i32 }} {}, {{ ptr, i32 }}* {}\n",
            lp, lpad_slot
        ));
        self.body.push_str(&format!(
            "  store ptr {}, ptr {}\n",
            lpad_slot, self.eh_resume_ptr_slot
        ));
        let exn = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = extractvalue {{ ptr, i32 }} {}, 0\n",
            exn, lp
        ));
        self.body.push_str(&format!(
            "  store ptr {}, ptr {}\n",
            exn, obj_slot
        ));
        // Se havia um `catch` ativo (ex.: exceção lançada dentro de um
        // `capture`), encerra-o antes de propagar a nova exceção.
        let end_lbl = self.get_unique_label("eh.endcatch");
        let go_lbl = self.get_unique_label("eh.go");
        let c = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = load i32, i32* {}\n",
            c, self.eh_caught_slot
        ));
        let is1 = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = icmp eq i32 {}, 1\n",
            is1, c
        ));
        self.body.push_str(&format!(
            "  br i1 {}, label %{}, label %{}\n",
            is1, end_lbl, go_lbl
        ));
        self.body.push_str(&format!("{}:\n", end_lbl));
        self.body.push_str("  call void @__cxa_end_catch()\n");
        self.body.push_str(&format!(
            "  store i32 0, i32* {}\n",
            self.eh_caught_slot
        ));
        self.body.push_str(&format!("  br label %{}\n", go_lbl));
        self.body.push_str(&format!("{}:\n", go_lbl));
        self.body.push_str(&format!(
            "  store i32 {}, i32* {}\n",
            EH_STATE_RESUME, self.eh_state_slot
        ));
        self.body
            .push_str(&format!("  br label %{}\n", target_label));
    }

    /// Após uma chamada nativa dentro de região de `tente`, verifica se
    /// o runtime registrou uma exceção pendente (nativos C não lançam
    /// diretamente) e a lança via `__cxa_throw`. O destino do unwind é o
    /// landing pad do contexto atual: corpo → dispatch do próprio
    /// `tente`; captura/finalmente → handler externo (exceções nesses
    /// blocos não são capturadas pelos captures do mesmo `tente`).
    pub(crate) fn emit_pending_exception_check(&mut self) {
        if self.eh_stack.is_empty() {
            return;
        }
        let ctx = &self.eh_stack[self.eh_stack.len() - 1];
        let lpad = match ctx.phase {
            EhFase::Corpo => Some(ctx.lpad_main.clone()),
            EhFase::Captura | EhFase::Finalmente => ctx.outer_lpad.clone(),
        };
        let exc = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = call ptr @porsol_take_exc()\n",
            exc
        ));
        let has = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = icmp ne ptr {}, null\n",
            has, exc
        ));
        let l_throw = self.get_unique_label("exc.pending");
        let l_cont = self.get_unique_label("exc.cont");
        self.body.push_str(&format!(
            "  br i1 {}, label %{}, label %{}\n",
            has, l_throw, l_cont
        ));
        self.body.push_str(&format!("{}:\n", l_throw));
        // O handle PorsolObj é copiado para storage de exceção antes do
        // lançamento (o ABI exige o cabeçalho __cxa_exception adjacente).
        let cp = self.emit_exc_copy_stdlib(&exc);
        match lpad {
            Some(lp) => {
                let ok = self.get_unique_label("exc.ok");
                self.body.push_str(&format!(
                    "  invoke void @__cxa_throw(ptr {}, ptr @.porsol_tinfo, ptr null) to label %{} unwind label %{}\n",
                    cp, ok, lp
                ));
                self.body.push_str(&format!("{}:\n", ok));
                self.body.push_str("  unreachable\n");
            }
            None => {
                self.body.push_str(&format!(
                    "  call void @__cxa_throw(ptr {}, ptr @.porsol_tinfo, ptr null)\n",
                    cp
                ));
                self.body.push_str("  unreachable\n");
            }
        }
        self.body.push_str(&format!("{}:\n", l_cont));
    }

    /// Copia um handle PorsolObj (exceção da stdlib) para storage
    /// alocado por `__cxa_allocate_exception` e retorna o ponteiro do
    /// objeto copiado. Cópia rasa: os campos do PorsolObj são
    /// compartilhados com o original (que permanece alocado).
    fn emit_exc_copy_stdlib(&mut self, obj_reg: &str) -> String {
        let sz = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = call i64 @porsol_obj_sizeof()\n",
            sz
        ));
        let exc = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = call ptr @__cxa_allocate_exception(i64 {})\n",
            exc, sz
        ));
        self.body.push_str(&format!(
            "  call void @llvm.memset.p0i8.i64(i8* align 1 {}, i8 0, i64 {}, i1 false)\n",
            exc, sz
        ));
        self.body.push_str(&format!(
            "  call void @llvm.memcpy.p0i8.p0i8.i64(i8* align 1 {}, i8* align 1 {}, i64 {}, i1 false)\n",
            exc, obj_reg, sz
        ));
        exc
    }

    /// Lança um handle PorsolObj (exceção `Sistema.Erros.*` da stdlib)
    /// via `__cxa_throw`, após copiá-lo para storage de exceção.
    fn emit_throw_stdlib_obj(&mut self, obj_reg: &str) {
        let exc = self.emit_exc_copy_stdlib(obj_reg);
        self.emit_throw_cxa(&exc);
    }

    /// Emite o teste de tipo de `capture` comparando o vtable pointer do
    /// objeto de exceção com os vtables das classes candidatas (a classe
    /// capturada e todas as suas subtipos conhecidas). Retorna a condição
    /// i1 (ou a constante "false" se não houver candidatas).
    fn emit_exception_type_test(&mut self, obj: &str, base_fqn: &str) -> Option<String> {
        // Exceções da stdlib são handles PorsolObj sem vtable: o teste
        // de tipo consulta o FQN registrado no objeto via runtime.
        if base_fqn.starts_with("Sistema.Erros.")
            && self.lib_classe_by_fqn(base_fqn).is_some()
        {
            let fqn_key = self.create_global_string(base_fqn);
            let is_a = self.get_unique_temp_name();
            self.body.push_str(&format!(
                "  {} = call i32 @porsol_obj_is_a(ptr {}, ptr {})\n",
                is_a, obj, fqn_key
            ));
            let cond = self.get_unique_temp_name();
            self.body.push_str(&format!(
                "  {} = icmp ne i32 {}, 0\n",
                cond, is_a
            ));
            return Some(cond);
        }
        let mut candidates: Vec<&String> = self
            .type_checker
            .classes
            .keys()
            .filter(|cand| {
                self.vtables.contains_key(*cand)
                    && self.type_checker.classe_e_subtipo_de(cand, base_fqn)
            })
            .collect();
        candidates.sort();
        if candidates.is_empty() {
            return None;
        }

        let vtpp = self.get_unique_temp_name();
        self.body.push_str(&format!(
            "  {} = bitcast ptr {} to i8***\n",
            vtpp, obj
        ));
        let vt = self.get_unique_temp_name();
        self.body
            .push_str(&format!("  {} = load i8**, i8*** {}\n", vt, vtpp));

        let mut result: Option<String> = None;
        for cand in candidates {
            let vt_len = self.vtables[cand].len() + 1;
            let vt_sym = self.vtable_global_symbol(cand);
            let elem0 = self.get_unique_temp_name();
            self.body.push_str(&format!(
                "  {} = getelementptr inbounds [{} x i8*], [{} x i8*]* {}, i32 0, i32 0\n",
                elem0, vt_len, vt_len, vt_sym
            ));
            let cmp = self.get_unique_temp_name();
            self.body.push_str(&format!(
                "  {} = icmp eq i8** {}, {}\n",
                cmp, vt, elem0
            ));
            result = Some(match result {
                None => cmp,
                Some(prev) => {
                    let or = self.get_unique_temp_name();
                    self.body.push_str(&format!(
                        "  {} = or i1 {}, {}\n",
                        or, prev, cmp
                    ));
                    or
                }
            });
        }
        result
    }
}
