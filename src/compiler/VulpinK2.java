// Launched as a Java source file against an installed Kotlin 2.3 JVM compiler.
// Only the compiler and its own dependencies are on the helper's classpath.
import com.intellij.lang.LighterASTNode;
import com.intellij.openapi.Disposable;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.util.concurrent.TimeUnit;
import kotlin.Unit;
import org.jetbrains.kotlin.fir.resolve.ScopeUtilsKt;
import org.jetbrains.kotlin.fir.scopes.CallableCopyTypeCalculator;
import org.jetbrains.kotlin.fir.symbols.impl.FirCallableSymbol;
import com.intellij.openapi.util.Disposer;
import com.intellij.openapi.util.Ref;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;
import org.jetbrains.kotlin.KtSourceElement;
import org.jetbrains.kotlin.KtRealSourceElementKind;
import org.jetbrains.kotlin.cli.common.arguments.K2JVMCompilerArguments;
import org.jetbrains.kotlin.cli.common.fir.FirDiagnosticsCompilerResultsReporter;
import org.jetbrains.kotlin.cli.common.messages.*;
import org.jetbrains.kotlin.cli.jvm.K2JVMCompiler;
import org.jetbrains.kotlin.cli.pipeline.ArgumentsPipelineArtifact;
import org.jetbrains.kotlin.cli.pipeline.jvm.*;
import org.jetbrains.kotlin.config.Services;
import org.jetbrains.kotlin.fir.FirElement;
import org.jetbrains.kotlin.fir.declarations.*;
import org.jetbrains.kotlin.fir.expressions.*;
import org.jetbrains.kotlin.fir.pipeline.SingleModuleFrontendOutput;
import org.jetbrains.kotlin.fir.references.FirResolvedNamedReference;
import org.jetbrains.kotlin.fir.renderer.*;
import org.jetbrains.kotlin.fir.types.*;
import org.jetbrains.kotlin.fir.visitors.FirVisitor;
import org.jetbrains.kotlin.lexer.KtTokens;

class VulpinK2 extends FirVisitor<Void,Void> implements MessageCollector {
    private final Map<String,Integer> sources = new HashMap<>();
    private final List<String> messages = new ArrayList<>();
    private final List<SingleModuleFrontendOutput> modules = new ArrayList<>();
    private List<String> files;
    private Disposable root;
    private int caret, smallest, diagnostics, receiverStart;
    private boolean errors, complete;
    private String inferred;
    private FirDeclaration target;
    private ConeKotlinType receiver;

    // Fields crossing the subprocess boundary are single-line and bounded.
    private static String field(String value) {
        return value.substring(0, Math.min(value.length(), 2048)).replaceAll("\\p{Cntrl}", " ");
    }

    public boolean hasErrors() { return errors; }
    public void clear() { errors = false; }

    public void report(CompilerMessageSeverity level, String text, CompilerMessageSourceLocation at) {
        if (!level.isError() && !level.isWarning()) return;
        errors |= level.isError();
        Integer index = at == null ? null : sources.get(at.getPath());
        if (index == null || at.getLine() < 1 || at.getColumn() < 1) {
            if (level.isError()) messages.add("fatal\t" + field(text));
            return;
        }
        if (diagnostics++ < 256) {
            messages.add((level.isError() ? "error" : "warning") + "\t" + index
                + "\t" + at.getLine() + "\t" + at.getColumn() + "\t" + field(text));
        }
    }

    // Only consider real named expressions and declarations under the caret.
    // Prefer the smallest source range so nested calls select the inner result.
    public Void visitElement(FirElement e, Void unused) {
        KtSourceElement src = e.getSource();
        if (complete) {
            if (e instanceof FirExpression expression && src != null && src.getEndOffset() == caret
                    && src.getStartOffset() < receiverStart) {
                var type = expression.getConeTypeOrNull();
                if (type != null && !(type instanceof ConeErrorType)) {
                    receiver = type;
                    receiverStart = src.getStartOffset();
                }
            }
            e.acceptChildren(this, null);
            return null;
        }
        if (src != null && src.getStartOffset() <= caret && caret <= src.getEndOffset()
                && src.getEndOffset() - src.getStartOffset() < smallest) {
            ConeKotlinType type = null;
            FirDeclaration declaration = null;
            String name = null;
            if (e instanceof FirQualifiedAccessExpression access
                    && access.getCalleeReference() instanceof FirResolvedNamedReference ref) {
                type = access.getConeTypeOrNull();
                declaration = ref.getResolvedSymbol().getFir();
                name = ref.getName().asString();
            } else if ((e instanceof FirProperty || e instanceof FirNamedFunction || e instanceof FirValueParameter)
                    && e instanceof FirCallableDeclaration decl
                    && decl.getReturnTypeRef() instanceof FirResolvedTypeRef ref) {
                type = ref.getConeType();
                name = decl.getSymbol().getName().asString();
            } else if (e instanceof FirLiteralExpression literal) {
                type = literal.getConeTypeOrNull();
            }
            if (type != null && !(type instanceof ConeErrorType)) {
                var value = new StringBuilder();
                new ConeTypeRendererForReadability(value, Map.of(), ConeIdShortRenderer::new).render(type, "");
                inferred = (name == null ? "" : name + ": ") + value;
                smallest = src.getEndOffset() - src.getStartOffset();
                target = declaration;
            }
        }
        e.acceptChildren(this, null);
        return null;
    }

    // Locate the declaration by FIR identity, including overloaded functions.
    // Report only its identifier, never the whole declaration or function body.
    private void definition(FirFile file) {
        int index = sources.get(file.getSourceFile().getPath());
        file.accept(new FirVisitor<Void,Void>() {
            public Void visitElement(FirElement element, Void unused) {
                if (element == target) {
                    var name = identifier(target.getSource());
                    if (name != null) location("def", index, name[0], name[1]);
                    target = null;
                }
                if (target != null) element.acceptChildren(this, null);
                return null;
            }
        }, null);
    }

    private static boolean real(KtSourceElement source) {
        return source != null && source.getKind() == KtRealSourceElementKind.INSTANCE;
    }

    private static int[] identifier(KtSourceElement src) {
        if (!real(src)) return null;
        var tree = src.getTreeStructure();
        var children = new Ref<LighterASTNode[]>();
        int count = tree.getChildren(src.getLighterASTNode(), children);
        try {
            for (int i = 0; i < count; i++) {
                var child = children.get()[i];
                if (child.getTokenType() == KtTokens.IDENTIFIER)
                    return new int[]{child.getStartOffset(), child.getEndOffset()};
            }
            return null;
        } finally {
            tree.disposeChildren(children.get(), count);
        }
    }

    private static void location(String kind, int index, int start, int end) {
        System.out.println(kind + "\t" + index + "\t" + start + "\t" + end);
    }

    private static boolean covers(KtSourceElement src, int offset) {
        return real(src) && src.getStartOffset() <= offset && offset <= src.getEndOffset();
    }

    private FirDeclaration referenceTarget(FirFile file) {
        var selected = new Ref<FirDeclaration>();
        file.accept(new FirVisitor<Void,Void>() {
            public Void visitElement(FirElement e, Void unused) {
                if (e instanceof FirResolvedNamedReference ref && covers(ref.getSource(), caret)) {
                    selected.set(ref.getResolvedSymbol().getFir());
                } else if ((e instanceof FirNamedFunction || e instanceof FirProperty || e instanceof FirValueParameter)
                        && e instanceof FirDeclaration decl && covers(decl.getSource(), caret)) {
                    var span = identifier(decl.getSource());
                    if (span != null && span[0] <= caret && caret <= span[1]) selected.set(decl);
                }
                e.acceptChildren(this, null);
                return null;
            }
        }, null);
        return selected.get();
    }

    private static boolean canRename(FirDeclaration decl) {
        if (!(decl instanceof FirNamedFunction fn)) return false;
        var status = fn.getStatus();
        boolean filePrivate = fn.getSymbol().getCallableId().getClassId() == null
            && status.getVisibility().getName().equals("private");
        return (fn.isLocal() || filePrivate) && fn.getReceiverParameter() == null
            && fn.getAnnotations().isEmpty() && !status.isOperator() && !status.isExternal()
            && !status.isExpect() && !status.isActual();
    }

    private void references(String active) {
        FirDeclaration selected = null;
        for (var module : modules)
            for (var file : module.getFir())
                if (active.equals(file.getSourceFile().getPath())) selected = referenceTarget(file);
        if (!(selected instanceof FirCallableDeclaration callable)) return;
        var hits = new HashSet<String>();
        var symbol = callable.getSymbol();
        System.out.println("symbol\t" + field(symbol.getName().asString()));
        boolean rename = canRename(callable) && !errors;
        for (var module : modules) {
            for (var file : module.getFir()) {
                int index = sources.get(file.getSourceFile().getPath());
                file.accept(new FirVisitor<Void,Void>() {
                    public Void visitElement(FirElement e, Void unused) {
                        if (hits.size() > 256) return null;
                        if (e == callable) {
                            var name = identifier(callable.getSource());
                            if (name != null) location("def", index, name[0], name[1]);
                        }
                        if (e instanceof FirResolvedNamedReference ref && ref.getResolvedSymbol() == symbol
                                && real(ref.getSource())) {
                            var src = ref.getSource();
                            int start = src.getStartOffset(), end = src.getEndOffset();
                            if (hits.add(index + ":" + start + ":" + end) && hits.size() <= 256)
                                location("use", index, start, end);
                        }
                        e.acceptChildren(this, null);
                        return null;
                    }
                }, null);
            }
        }
        if (hits.size() > 256) System.out.println("usage-limit");
        if (rename && hits.size() <= 256) System.out.println("renameable");
    }

    private void load() throws Exception {
        if (root != null) Disposer.dispose(root);
        sources.clear();
        modules.clear();
        messages.clear();
        diagnostics = 0;
        errors = false;
        files = Files.readAllLines(Path.of("sources"));
        for (int i = 0; i < files.size(); i++) sources.put(files.get(i), i);
        var collector = new GroupingMessageCollector(this, false, false);
        var options = new K2JVMCompilerArguments();
        options.setFreeArgs(files);
        options.setClasspath(Files.readString(Path.of("classpath")));
        options.setJvmTarget(System.getProperty("vulpin.jvm.target"));
        options.setKotlinHome(System.getProperty("kotlin.home"));
        options.setUseFirLT(true);
        options.setDisableDefaultScriptingPlugin(true);
        var common = Files.readAllLines(Path.of("common"));
        if (!common.isEmpty()) {
            options.setMultiPlatform(true);
            options.setCommonSources(common.toArray(String[]::new));
        }
        root = Disposer.newDisposable();
        var cli = new ArgumentsPipelineArtifact<>(options, Services.EMPTY, root, collector,
            new K2JVMCompiler().getDefaultPerformanceManager());
        var config = JvmConfigurationPipelinePhase.INSTANCE.executePhase(cli);
        var front = JvmFrontendPipelinePhase.INSTANCE.executePhase(config);
        collector.flush();
        if (front == null) throw new IllegalStateException("Kotlin frontend unavailable");
        FirDiagnosticsCompilerResultsReporter.INSTANCE.reportToMessageCollector(front.getDiagnosticCollector(), this, false);
        // Kotlin's inline class makes this JVM method name invalid in Java source.
        var getter = Arrays.stream(front.getClass().getMethods())
            .filter(m -> m.getName().startsWith("getFrontendOutput-")).findFirst().orElseThrow();
        for (Object module : (List<?>) getter.invoke(front))
            modules.add((SingleModuleFrontendOutput) module);
    }

    private void members(SingleModuleFrontendOutput module, String prefix) {
        if (receiver == null) return;
        var scope = ScopeUtilsKt.scope(receiver, module.getSession(), module.getScopeSession(),
            CallableCopyTypeCalculator.DoNothing.INSTANCE, FirResolvePhase.BODY_RESOLVE);
        if (scope == null) return;
        var names = scope.getCallableNames().stream()
            .filter(n -> !n.isSpecial() && n.asString().startsWith(prefix))
            .sorted(Comparator.comparing(n -> n.asString())).limit(80).toList();
        var emitted = new HashSet<String>();
        for (var name : names) {
            scope.processPropertiesByName(name, symbol -> {
                member(symbol, "Property", emitted);
                return Unit.INSTANCE;
            });
            scope.processFunctionsByName(name, symbol -> {
                member(symbol, "Function", emitted);
                return Unit.INSTANCE;
            });
        }
    }

    private void member(FirCallableSymbol<?> symbol, String kind, Set<String> emitted) {
        var status = symbol.getResolvedStatus();
        if (status.isStatic() || !status.getVisibility().getName().equals("public")) return;
        String name = symbol.getName().asString();
        if (!name.matches("[\\p{L}_][\\p{L}\\p{N}_]*") || !emitted.add(name + kind)) return;
        System.out.println("member\t" + name + "\t" + kind + "\t"
            + field(ConeTypeUtilsKt.renderReadable(symbol.getResolvedReturnType())));
    }

    private void query(String line) throws Exception {
        var request = line.split("\t", -1);
        target = null;
        receiver = null;
        if (Integer.parseInt(request[0]) > 0) load();
        String active = files.get(Integer.parseInt(request[1]));
        caret = Integer.parseInt(request[2]);
        if (request[3].equals("references")) {
            references(active);
            System.out.println("done");
            System.out.flush();
            return;
        }
        complete = request[3].equals("complete");
        smallest = Integer.MAX_VALUE;
        receiverStart = Integer.MAX_VALUE;
        inferred = null;
        if (!complete) messages.forEach(System.out::println);
        for (var module : modules) {
            for (var file : module.getFir()) {
                if (!active.equals(file.getSourceFile().getPath())) continue;
                file.accept(this, null);
                if (complete) members(module, request[4]);
            }
        }
        if (!complete) {
            if (inferred != null) System.out.println("type\t" + field(inferred));
            if (target != null && target.getSource() != null)
                for (var module : modules)
                    for (var file : module.getFir()) if (target != null) definition(file);
            if (diagnostics > 256) System.out.println("truncated");
        }
        System.out.println("done");
        System.out.flush();
    }

    public static void main(String[] args) throws Exception {
        var helper = new VulpinK2();
        // Reap idle compiler state even when a project window stays open.
        var timer = new java.util.Timer(true);
        try (var input = new BufferedReader(new InputStreamReader(System.in))) {
            while (true) {
                var idle = new java.util.TimerTask() {
                    public void run() { System.exit(0); }
                };
                timer.schedule(idle, TimeUnit.SECONDS.toMillis(60));
                String line = input.readLine();
                idle.cancel();
                timer.purge();
                if (line == null) break;
                helper.query(line);
            }
        } finally {
            timer.cancel();
            if (helper.root != null) Disposer.dispose(helper.root);
        }
    }
}
